/*
 * Copyright 2025 LiveKit, Inc.
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#include "livekit/peer_connection_factory.h"

#include <algorithm>
#include <cmath>
#include <condition_variable>
#include <memory>
#include <mutex>
#include <optional>
#include <utility>
#include <vector>

#include "api/audio_codecs/builtin_audio_decoder_factory.h"
#include "api/audio_codecs/builtin_audio_encoder_factory.h"
#include "api/audio/builtin_audio_processing_builder.h"
#include "api/create_modular_peer_connection_factory.h"
#include "api/environment/environment_factory.h"
#include "api/field_trials_view.h"
#include "api/peer_connection_interface.h"
#include "api/rtc_error.h"
#include "api/enable_media.h"
#include "api/rtc_event_log/rtc_event_log_factory.h"
#include "api/task_queue/default_task_queue_factory.h"
#include "api/video_codecs/builtin_video_decoder_factory.h"
#include "api/video_codecs/builtin_video_encoder_factory.h"
#include "api/audio/audio_device.h"
#include "api/audio_options.h"
#include "livekit/adm_proxy.h"
#include "livekit/audio_track.h"
#include "livekit/peer_connection.h"
#include "livekit/rtc_error.h"
#include "livekit/rtp_parameters.h"
#include "livekit/video_decoder_factory.h"
#include "livekit/video_encoder_factory.h"
#include "livekit/webrtc.h"
#include "modules/audio_processing/audio_buffer.h"
#include "rtc_base/thread.h"
#include "webrtc-sys/src/peer_connection.rs.h"
#include "webrtc-sys/src/peer_connection_factory.rs.h"

namespace livekit_ffi {
namespace {

constexpr char kForcePlayoutDelayFieldTrial[] =
    "WebRTC-ForcePlayoutDelay/min_ms:0,max_ms:0/";
constexpr char kForcePlayoutDelayValue[] = "min_ms:0,max_ms:0";

// PERSEPHONE PATCH (ADR-0062): the live factories and the microphone gain
// that every one of them applies. A factory registers itself after it is
// built and leaves before it is torn down. The mutex guards these fields
// only: no blocking call runs while it is held. A state read holds no lock
// while it queries a factory; it puts that factory in `reading`, and a
// factory that leaves waits on `idle` until no read of its own runs. A read
// of another factory never holds it up.
struct CaptureGainRegistry {
  std::mutex mutex;
  std::condition_variable idle;
  std::vector<const PeerConnectionFactory*> factories;
  uint16_t gain_percent = 100;
  // PERSEPHONE PATCH (ADR-0062 amendment of 2026-12-05): the adaptive
  // digital gain controller (AGC2) that the automatic level uses. Off until
  // the call worker asks for it.
  bool adaptive_level = false;
  // The factory of each state read in progress, once for each read.
  std::vector<const PeerConnectionFactory*> reading;
};

CaptureGainRegistry& capture_gain_registry() {
  static CaptureGainRegistry registry;
  return registry;
}

constexpr uint16_t kMaxCaptureGainPercent = 400;

int8_t tri_state(const std::optional<bool>& value) {
  return value.has_value() ? (*value ? 1 : 0) : -1;
}

// PERSEPHONE PATCH (ADR-0062 amendment of 2026-12-05): the first
// configuration of each factory's audio processing module. For automatic
// gain control the voice engine turns on AGC1 in its adaptive analog mode
// only. That mode corrects the speech level with its digital compressor, at
// most 12 dB (`kMaxCompressionGain`), and asks the system microphone volume
// for the rest. libwebrtc's device buffer never reports that volume to the
// module nor applies the one AGC1 asks for, so a microphone that needs more
// than 12 dB stays quiet. The automatic level uses the adaptive digital
// controller (AGC2) instead, which can add up to 50 dB and brings speech to
// a steady level (`apply_capture_settings`). AGC1's own digital stage is
// off, so the two never both compress. It is off here, in the first
// configuration, so no AGC1 manager is ever made with it on: the module
// reads it only when it makes that manager, and the voice engine turns AGC1
// on each time a peer connection starts the engine
// (`WebRtcVoiceEngine::Init`), so a later change might not reach a manager
// that exists. AGC1 still runs its analog part, which changes no sound here.
webrtc::AudioProcessing::Config initial_capture_config() {
  webrtc::AudioProcessing::Config config;
  config.gain_controller1.analog_gain_controller.enable_digital_adaptive =
      false;
  return config;
}

// PERSEPHONE PATCH (ADR-0074): RNNoise after the audio processing module's
// own processing. The module calls Initialize and Process under its capture
// lock, on its capture thread, so the denoiser is never used by two threads
// at once. The Rust side (`src/denoise.rs`) denoises 48 kHz frames of 480
// samples, for at most two channels, while strong noise suppression is on,
// and lets everything else pass through. The module owns this object and
// drops it with itself; it holds no reference to anything else.
class RnnoiseCapturePostProcessor final : public webrtc::CustomProcessing {
 public:
  RnnoiseCapturePostProcessor() : denoiser_(new_capture_denoiser()) {}

  void Initialize(int sample_rate_hz, int num_channels) override {
    denoiser_->initialize(sample_rate_hz, num_channels);
  }

  void Process(webrtc::AudioBuffer* audio) override {
    if (audio == nullptr || !denoiser_->begin_frame()) {
      return;
    }
    float* const* channels = audio->channels();
    const size_t frames = audio->num_frames();
    for (size_t channel = 0; channel < audio->num_channels(); ++channel) {
      denoiser_->process_channel(
          channel, rust::Slice<float>(channels[channel], frames));
    }
  }

  std::string ToString() const override { return "RNNoise"; }

  void SetRuntimeSetting(
      webrtc::AudioProcessing::RuntimeSetting /* setting */) override {}

 private:
  rust::Box<CaptureDenoiser> denoiser_;
};

class ZeroPlayoutDelayFieldTrials final : public webrtc::FieldTrialsView {
 public:
  std::string Lookup(absl::string_view key) const override {
    return key == "WebRTC-ForcePlayoutDelay" ? kForcePlayoutDelayValue : "";
  }

  std::unique_ptr<webrtc::FieldTrialsView> CreateCopy() const override {
    return std::make_unique<ZeroPlayoutDelayFieldTrials>();
  }
};

// Enables SPED (DTLS-in-STUN) via the WebRTC-IceHandshakeDtls field trial.
// SNAP (SCTP-INIT-in-SDP) is intentionally NOT set here: it maps to the
// immutable enable_sctp_snap RTCConfiguration field, so it must be carried on
// the RtcConfiguration (see RtcConfiguration.enable_sctp_snap) to stay
// consistent across create + set_configuration. Enabling it via a field trial
// makes set_configuration fail ("Modifying the configuration in an unsupported
// way").
class EnableWarpFieldTrials final : public webrtc::FieldTrialsView {
 public:
  std::string Lookup(absl::string_view key) const override {
    if (key == "WebRTC-IceHandshakeDtls") {
      return "Enabled";
    }
    return "";
  }

  std::unique_ptr<webrtc::FieldTrialsView> CreateCopy() const override {
    return std::make_unique<EnableWarpFieldTrials>();
  }
};

// An Environment accepts a single FieldTrialsView, so to enable several
// independent trial groups (e.g. zero-playout-delay AND WARP) we combine their
// views into one: Lookup delegates to each sub-view and returns the first
// non-empty result. The groups' keys are disjoint, so ordering is irrelevant.
class CompositeFieldTrials final : public webrtc::FieldTrialsView {
 public:
  explicit CompositeFieldTrials(
      std::vector<std::unique_ptr<webrtc::FieldTrialsView>> views)
      : views_(std::move(views)) {}

  std::string Lookup(absl::string_view key) const override {
    for (const auto& view : views_) {
      std::string value = view->Lookup(key);
      if (!value.empty()) {
        return value;
      }
    }
    return "";
  }

  std::unique_ptr<webrtc::FieldTrialsView> CreateCopy() const override {
    std::vector<std::unique_ptr<webrtc::FieldTrialsView>> copies;
    copies.reserve(views_.size());
    for (const auto& view : views_) {
      copies.push_back(view->CreateCopy());
    }
    return std::make_unique<CompositeFieldTrials>(std::move(copies));
  }

 private:
  std::vector<std::unique_ptr<webrtc::FieldTrialsView>> views_;
};

// zero_playout_delay and enable_warp are independent and may both be enabled;
// their field-trial views are composed into one.
webrtc::Environment CreateEnvironment(bool zero_playout_delay,
                                      bool enable_warp) {
  std::vector<std::unique_ptr<webrtc::FieldTrialsView>> views;
  if (zero_playout_delay) {
    views.push_back(std::make_unique<ZeroPlayoutDelayFieldTrials>());
  }
  if (enable_warp) {
    views.push_back(std::make_unique<EnableWarpFieldTrials>());
  }

  if (views.empty()) {
    return webrtc::CreateEnvironment();
  }
  return webrtc::CreateEnvironment(
      std::make_unique<CompositeFieldTrials>(std::move(views)));
}

}  // namespace

class PeerConnectionObserver;

PeerConnectionFactory::PeerConnectionFactory(
    std::shared_ptr<RtcRuntime> rtc_runtime)
    : PeerConnectionFactory(std::move(rtc_runtime), false, false) {}

PeerConnectionFactory::PeerConnectionFactory(
    std::shared_ptr<RtcRuntime> rtc_runtime,
    bool zero_playout_delay)
    : PeerConnectionFactory(std::move(rtc_runtime), zero_playout_delay, false) {}

PeerConnectionFactory::PeerConnectionFactory(
    std::shared_ptr<RtcRuntime> rtc_runtime,
    bool zero_playout_delay,
    bool enable_warp)
    : rtc_runtime_(rtc_runtime),
      env_(CreateEnvironment(zero_playout_delay, enable_warp)) {
  webrtc::PeerConnectionFactoryDependencies dependencies;
  dependencies.network_thread = rtc_runtime_->network_thread();
  dependencies.worker_thread = rtc_runtime_->worker_thread();
  dependencies.signaling_thread = rtc_runtime_->signaling_thread();
  dependencies.socket_factory = rtc_runtime_->network_thread()->socketserver();
  dependencies.event_log_factory = std::make_unique<webrtc::RtcEventLogFactory>();
  dependencies.env = env_;

  if (zero_playout_delay) {
    RTC_LOG(LS_INFO) << "WebRTC zero playout delay enabled with field trial: "
                     << kForcePlayoutDelayFieldTrial;
  }

  if (enable_warp) {
    RTC_LOG(LS_INFO) << "WebRTC WARP: SPED enabled via field trial "
                        "WebRTC-IceHandshakeDtls/Enabled/ (SNAP via "
                        "RtcConfiguration.enable_sctp_snap)";
  }

  // Create AdmProxy - it creates and initializes Platform ADM internally
  adm_proxy_ = rtc_runtime_->worker_thread()->BlockingCall([&] {
    return webrtc::make_ref_counted<livekit_ffi::AdmProxy>(
        env_, rtc_runtime_->worker_thread());
  });
  audio_device_ =
      std::make_shared<AudioDeviceController>(rtc_runtime_, adm_proxy_);

  dependencies.adm = adm_proxy_;

  auto video_encoder_factory =
      std::make_unique<livekit_ffi::VideoEncoderFactory>();
  video_encoder_factory_ = video_encoder_factory.get();
  dependencies.video_encoder_factory = std::move(video_encoder_factory);
  dependencies.video_decoder_factory =
      std::move(std::make_unique<livekit_ffi::VideoDecoderFactory>());
  dependencies.audio_encoder_factory = webrtc::CreateBuiltinAudioEncoderFactory();
  dependencies.audio_decoder_factory = webrtc::CreateBuiltinAudioDecoderFactory();
  // PERSEPHONE PATCH (ADR-0062): the module is built here and handed to the
  // voice engine, so the microphone gain can reach it. It is the module that
  // BuiltinAudioProcessingBuilder would have built, with two additions:
  // PERSEPHONE PATCH (ADR-0074): RNNoise as its capture post-processor.
  // PERSEPHONE PATCH (ADR-0062 amendment of 2026-12-05): the first
  // configuration from `initial_capture_config`.
  audio_processing_ =
      webrtc::BuiltinAudioProcessingBuilder(initial_capture_config())
          .SetCapturePostProcessing(
              std::make_unique<RnnoiseCapturePostProcessor>())
          .Build(env_);
  if (audio_processing_) {
    dependencies.audio_processing_builder =
        webrtc::CustomAudioProcessing(audio_processing_);
  } else {
    // The engine builds its own module, which the gain cannot reach: the
    // gain setter reports false while this factory lives.
    RTC_LOG(LS_ERROR) << "No audio processing module was built; the "
                         "microphone gain and RNNoise cannot apply";
    dependencies.audio_processing_builder =
        std::make_unique<webrtc::BuiltinAudioProcessingBuilder>();
  }

  webrtc::EnableMedia(dependencies);
  peer_factory_ =
      webrtc::CreateModularPeerConnectionFactory(std::move(dependencies));

  if (peer_factory_.get() == nullptr) {
    RTC_LOG_ERR(LS_ERROR) << "Failed to create PeerConnectionFactory";
    return;
  }

  // PERSEPHONE PATCH (ADR-0062): join the registry and take the gain that is
  // set now, so a gain chosen before the factory exists still applies.
  CaptureGainRegistry& registry = capture_gain_registry();
  std::lock_guard<std::mutex> lock(registry.mutex);
  registry.factories.push_back(this);
  apply_capture_settings(registry.gain_percent, registry.adaptive_level);
}

PeerConnectionFactory::~PeerConnectionFactory() {
  RTC_LOG(LS_VERBOSE) << "PeerConnectionFactory::~PeerConnectionFactory()";

  // PERSEPHONE PATCH (ADR-0062): leave the registry first, so no gain change
  // reaches a factory that is being torn down, and wait for a state read
  // that picked this factory before it left. Reads of other factories do
  // not hold this up.
  {
    CaptureGainRegistry& registry = capture_gain_registry();
    std::unique_lock<std::mutex> lock(registry.mutex);
    registry.factories.erase(std::remove(registry.factories.begin(),
                                         registry.factories.end(), this),
                             registry.factories.end());
    registry.idle.wait(lock, [&registry, this] {
      return std::find(registry.reading.begin(), registry.reading.end(),
                       this) == registry.reading.end();
    });
  }
  audio_processing_ = nullptr;
  peer_factory_ = nullptr;
  audio_device_ = nullptr;
  rtc_runtime_->worker_thread()->BlockingCall(
      [this] { adm_proxy_ = nullptr; });
}

std::shared_ptr<PeerConnection> PeerConnectionFactory::create_peer_connection(
    RtcConfiguration config,
    rust::Box<PeerConnectionObserverWrapper> observer) const {
  std::shared_ptr<PeerConnection> pc = std::make_shared<PeerConnection>(
      rtc_runtime_, peer_factory_, std::move(observer));

  if (!pc->Initialize(to_native_rtc_configuration(config))) {
    throw std::runtime_error(serialize_error(to_error(webrtc::RTCError(
        webrtc::RTCErrorType::INTERNAL_ERROR, "failed to initialize pc"))));
  }

  return pc;
}

std::shared_ptr<VideoTrack> PeerConnectionFactory::create_video_track(
    rust::String label,
    std::shared_ptr<VideoTrackSource> source) const {
  return std::static_pointer_cast<VideoTrack>(
      rtc_runtime_->get_or_create_media_stream_track(
          peer_factory_->CreateVideoTrack(source->get(), label.c_str())));
}

std::shared_ptr<AudioTrack> PeerConnectionFactory::create_audio_track(
    rust::String label,
    std::shared_ptr<AudioTrackSource> source) const {
  return std::static_pointer_cast<AudioTrack>(
      rtc_runtime_->get_or_create_media_stream_track(
          peer_factory_->CreateAudioTrack(label.c_str(), source->get().get())));
}

std::shared_ptr<AudioTrack> PeerConnectionFactory::create_device_audio_track(
    rust::String label) const {
  // Create an audio source that uses the ADM for capture
  webrtc::AudioOptions audio_options;
  audio_options.echo_cancellation = true;
  audio_options.auto_gain_control = true;
  audio_options.noise_suppression = true;

  webrtc::scoped_refptr<webrtc::AudioSourceInterface> audio_source =
      peer_factory_->CreateAudioSource(audio_options);

  if (!audio_source) {
    RTC_LOG(LS_ERROR) << "Failed to create device audio source";
    return nullptr;
  }

  return std::static_pointer_cast<AudioTrack>(
      rtc_runtime_->get_or_create_media_stream_track(
          peer_factory_->CreateAudioTrack(label.c_str(), audio_source.get())));
}

RtpCapabilities PeerConnectionFactory::rtp_sender_capabilities(
    MediaType type) const {
  return to_rust_rtp_capabilities(peer_factory_->GetRtpSenderCapabilities(
      static_cast<webrtc::MediaType>(type)));
}

RtpCapabilities PeerConnectionFactory::rtp_receiver_capabilities(
    MediaType type) const {
  return to_rust_rtp_capabilities(peer_factory_->GetRtpReceiverCapabilities(
      static_cast<webrtc::MediaType>(type)));
}

rust::Vec<rust::String> PeerConnectionFactory::video_encoder_backend_codecs(
    VideoEncoderBackend backend) const {
  rust::Vec<rust::String> codecs;
  if (!peer_factory_) {
    return codecs;
  }
  for (const auto& codec : video_encoder_factory_->BackendCodecs(backend)) {
    codecs.push_back(codec);
  }
  return codecs;
}

// PERSEPHONE PATCH (ADR-0062). The voice engine reads the module's
// configuration, changes some fields and applies it again on the worker
// thread (`ApplyOptions`), so this does the same there and no change is
// lost between the read and the write. The engine leaves
// `capture_level_adjustment` alone. libwebrtc's CaptureLevelsAdjuster takes
// any `pre_gain` from 0 and multiplies each sample by it, so a factor under 1
// lowers the sound.
//
// The task is posted, not waited for: the caller holds the registry mutex,
// and the settings have no result. The caller posts under that mutex, so
// the tasks reach each worker thread in the order of the registry's
// settings, and a thread runs its tasks in order: the newest settings are
// applied last, and a later read on that thread sees them. The task holds
// its own reference to the module, so a factory torn down before the task
// runs is no problem. False when this factory has no module to take them.
//
// PERSEPHONE PATCH (ADR-0062 amendment of 2026-12-05): the automatic level.
// The voice engine never touches `gain_controller2`, so the adaptive
// digital controller (AGC2) set here stays when the engine applies its
// options. See `initial_capture_config` for why it does the work of the
// automatic level, and why AGC1's own digital stage is off.
bool PeerConnectionFactory::apply_capture_settings(uint16_t percent,
                                                   bool adaptive_level) const {
  if (!audio_processing_ || percent > kMaxCaptureGainPercent) {
    return false;
  }
  const float factor = static_cast<float>(percent) / 100.0f;
  rtc_runtime_->worker_thread()->PostTask(
      [apm = audio_processing_, factor, adaptive_level] {
        webrtc::AudioProcessing::Config config = apm->GetConfig();
        config.capture_level_adjustment.enabled = factor != 1.0f;
        config.capture_level_adjustment.pre_gain_factor = factor;
        config.gain_controller2.enabled = adaptive_level;
        config.gain_controller2.adaptive_digital.enabled = adaptive_level;
        config.gain_controller2.input_volume_controller.enabled = false;
        apm->ApplyConfig(config);
      });
  return true;
}

namespace {

// PERSEPHONE PATCH (ADR-0062): the report when no module answers.
CaptureProcessing unknown_capture_processing() {
  CaptureProcessing state{};
  state.gain_percent = 100;
  state.echo_requested = state.echo_active = -1;
  state.noise_requested = state.noise_active = -1;
  state.agc_requested = state.agc_active = -1;
  return state;
}

}  // namespace

// The gain is read on the worker thread, after any gain task posted before
// this call (see apply_capture_gain). A factory with no module of its own
// (its build failed) is still found: only its gain is unknown, and the
// device and the voice engine's report are still read, because that is the
// case the log must explain.
CaptureProcessing PeerConnectionFactory::capture_processing() const {
  CaptureProcessing state = unknown_capture_processing();
  if (!peer_factory_) {
    return state;
  }
  state.found = true;
  if (audio_processing_) {
    state.module = true;
    rtc_runtime_->worker_thread()->BlockingCall([this, &state] {
      const webrtc::AudioProcessing::Config config =
          audio_processing_->GetConfig();
      if (config.capture_level_adjustment.enabled) {
        state.gain_percent = static_cast<uint32_t>(std::lround(
            config.capture_level_adjustment.pre_gain_factor * 100.0f));
      }
      // PERSEPHONE PATCH (ADR-0062 amendment of 2026-12-05).
      state.adaptive_level = config.gain_controller2.enabled &&
                             config.gain_controller2.adaptive_digital.enabled;
      // AGC1 compresses digitally unless its analog part runs with the
      // digital stage off (`initial_capture_config`).
      const auto& analog = config.gain_controller1.analog_gain_controller;
      state.agc1_digital =
          config.gain_controller1.enabled &&
          (!analog.enabled || analog.enable_digital_adaptive);
    });
  }
  // The audio device module's own state, read outside the lambda above: the
  // proxy marshals each call to the worker thread itself.
  if (adm_proxy_) {
    state.playout_initialized = adm_proxy_->PlayoutIsInitialized();
    state.playing = adm_proxy_->Playing();
    state.recording = adm_proxy_->Recording();
  }
  const webrtc::AudioProcessingState reported =
      peer_factory_->GetAudioProcessingState();
  state.echo_requested = tri_state(reported.echo_cancellation.requested_enabled);
  state.echo_active = tri_state(reported.echo_cancellation.software_active);
  state.noise_requested = tri_state(reported.noise_suppression.requested_enabled);
  state.noise_active = tri_state(reported.noise_suppression.software_active);
  state.agc_requested = tri_state(reported.auto_gain_control.requested_enabled);
  state.agc_active = tri_state(reported.auto_gain_control.software_active);
  return state;
}

bool set_capture_gain_percent(uint16_t percent) {
  if (percent > kMaxCaptureGainPercent) {
    return false;
  }
  CaptureGainRegistry& registry = capture_gain_registry();
  std::lock_guard<std::mutex> lock(registry.mutex);
  registry.gain_percent = percent;
  // Each call only posts a task, so the mutex is held for no wait. With no
  // live factory the gain waits for the next one.
  bool taken = true;
  for (const PeerConnectionFactory* factory : registry.factories) {
    taken = factory->apply_capture_settings(percent, registry.adaptive_level) &&
            taken;
  }
  return taken;
}

// PERSEPHONE PATCH (ADR-0062 amendment of 2026-12-05): as the gain above.
bool set_capture_adaptive_level(bool on) {
  CaptureGainRegistry& registry = capture_gain_registry();
  std::lock_guard<std::mutex> lock(registry.mutex);
  registry.adaptive_level = on;
  bool taken = true;
  for (const PeerConnectionFactory* factory : registry.factories) {
    taken = factory->apply_capture_settings(registry.gain_percent, on) && taken;
  }
  return taken;
}

namespace {

// PERSEPHONE PATCH (ADR-0062): one state read of `factory` in progress.
// While it lives, that factory waits in its destructor if it leaves the
// registry, so the read can use it with no lock held, also if the read
// throws.
class CaptureRead {
 public:
  CaptureRead(CaptureGainRegistry& registry,
              const PeerConnectionFactory* factory)
      : registry_(registry), factory_(factory) {}
  CaptureRead(const CaptureRead&) = delete;
  CaptureRead& operator=(const CaptureRead&) = delete;
  ~CaptureRead() {
    {
      std::lock_guard<std::mutex> lock(registry_.mutex);
      const auto entry = std::find(registry_.reading.begin(),
                                   registry_.reading.end(), factory_);
      if (entry != registry_.reading.end()) {
        registry_.reading.erase(entry);
      }
    }
    registry_.idle.notify_all();
  }

 private:
  CaptureGainRegistry& registry_;
  const PeerConnectionFactory* factory_;
};

}  // namespace

// The oldest live factory: in the call worker, LiveKit's one runtime
// factory, which every room and the platform audio module share.
CaptureProcessing capture_processing_state() {
  CaptureGainRegistry& registry = capture_gain_registry();
  const PeerConnectionFactory* factory = nullptr;
  {
    std::lock_guard<std::mutex> lock(registry.mutex);
    if (registry.factories.empty()) {
      return unknown_capture_processing();
    }
    factory = registry.factories.front();
    registry.reading.push_back(factory);
  }
  const CaptureRead read(registry, factory);
  return factory->capture_processing();
}

std::shared_ptr<AudioDeviceController> PeerConnectionFactory::audio_device() const {
  return audio_device_;
}

bool PeerConnectionFactory::zero_playout_delay_enabled() const {
  return env_.field_trials().Lookup("WebRTC-ForcePlayoutDelay") ==
         kForcePlayoutDelayValue;
}

std::shared_ptr<PeerConnectionFactory> create_peer_connection_factory() {
  return std::make_shared<PeerConnectionFactory>(RtcRuntime::create());
}

std::shared_ptr<PeerConnectionFactory>
create_peer_connection_factory_with_zero_playout_delay() {
  return std::make_shared<PeerConnectionFactory>(RtcRuntime::create(), true);
}

std::shared_ptr<PeerConnectionFactory>
create_peer_connection_factory_with_options(bool zero_playout_delay,
                                            bool enable_warp) {
  return std::make_shared<PeerConnectionFactory>(RtcRuntime::create(),
                                                 zero_playout_delay,
                                                 enable_warp);
}

}  // namespace livekit_ffi
