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

#pragma once

#include "api/audio/audio_processing.h"
#include "api/environment/environment_factory.h"
#include "api/peer_connection_interface.h"
#include "api/scoped_refptr.h"
#include "api/task_queue/task_queue_factory.h"
#include "livekit/adm_proxy.h"
#include "livekit/audio_device_controller.h"
#include "media_stream.h"
#include "rtp_parameters.h"
#include "rust/cxx.h"
#include "webrtc.h"

namespace livekit_ffi {
class PeerConnectionFactory;
class AudioDeviceController;
class PeerConnectionObserverWrapper;
class VideoEncoderFactory;
}  // namespace livekit_ffi
#include "webrtc-sys/src/peer_connection_factory.rs.h"

namespace livekit_ffi {

class PeerConnection;
struct RtcConfiguration;

webrtc::PeerConnectionInterface::RTCConfiguration to_native_rtc_configuration(
    RtcConfiguration config);

class PeerConnectionFactory {
 public:
  explicit PeerConnectionFactory(std::shared_ptr<RtcRuntime> rtc_runtime);
  PeerConnectionFactory(std::shared_ptr<RtcRuntime> rtc_runtime,
                        bool zero_playout_delay);
  PeerConnectionFactory(std::shared_ptr<RtcRuntime> rtc_runtime,
                        bool zero_playout_delay,
                        bool enable_warp);
  ~PeerConnectionFactory();

  std::shared_ptr<PeerConnection> create_peer_connection(
      RtcConfiguration config,
      rust::Box<PeerConnectionObserverWrapper> observer) const;

  std::shared_ptr<VideoTrack> create_video_track(
      rust::String label,
      std::shared_ptr<VideoTrackSource> source) const;

  std::shared_ptr<AudioTrack> create_audio_track(
      rust::String label,
      std::shared_ptr<AudioTrackSource> source) const;

  // Create an audio track that uses the ADM for capture (microphone)
  // This creates a track that captures from the selected recording device
  std::shared_ptr<AudioTrack> create_device_audio_track(
      rust::String label) const;

  RtpCapabilities rtp_sender_capabilities(MediaType type) const;

  RtpCapabilities rtp_receiver_capabilities(MediaType type) const;

  // SDP codec names (VP8, VP9, AV1, H264, H265) that `backend` can produce
  // with this factory's video encoders.
  rust::Vec<rust::String> video_encoder_backend_codecs(
      VideoEncoderBackend backend) const;

  std::shared_ptr<RtcRuntime> rtc_runtime() const { return rtc_runtime_; }
  std::shared_ptr<AudioDeviceController> audio_device() const;
  bool zero_playout_delay_enabled() const;

 private:
  // PERSEPHONE PATCH (ADR-0062): the settings and the state read are safe
  // only through the registry: a settings change holds the registry's
  // mutex, so a factory that left it gets none, and a state read records
  // the factory, so its destructor waits for the read. So only the registry
  // functions below may call these.
  friend bool set_capture_gain_percent(uint16_t percent);
  friend bool set_capture_adaptive_level(bool on);
  friend CaptureProcessing capture_processing_state();
  // Sets the capture level adjustment (the microphone gain, applied before
  // any processing) and the adaptive digital gain controller (AGC2, the
  // automatic level; amendment of 2026-12-05) of this factory's audio
  // processing module. Runs on the worker thread, as the voice engine does
  // when it reads and writes the same configuration. False when the factory
  // has no module to take them.
  bool apply_capture_settings(uint16_t percent, bool adaptive_level) const;
  // What this factory does now: the gain of its audio processing module
  // (`module` is false when it has none), what the voice engine reports for
  // its processing, and what the audio device module does.
  CaptureProcessing capture_processing() const;

  // Declaration order matters: rtc_runtime_ must be declared before
  // adm_proxy_/audio_device_ so it is destroyed last. Releasing the proxy
  // does a BlockingCall onto the runtime's worker thread, which must still
  // be running at that point.
  std::shared_ptr<RtcRuntime> rtc_runtime_;
  webrtc::scoped_refptr<AdmProxy> adm_proxy_;
  std::shared_ptr<AudioDeviceController> audio_device_;
  webrtc::scoped_refptr<webrtc::PeerConnectionFactoryInterface> peer_factory_;
  // PERSEPHONE PATCH (ADR-0062): the audio processing module that
  // peer_factory_'s voice engine uses. Built here, and handed to the engine
  // through CustomAudioProcessing, so the gain can reach it. Ref counted: the
  // engine holds its own reference.
  webrtc::scoped_refptr<webrtc::AudioProcessing> audio_processing_;
  // Not owned: the media engine inside peer_factory_ owns it, so it lives as
  // long as peer_factory_ does.
  const VideoEncoderFactory* video_encoder_factory_ = nullptr;
  webrtc::Environment env_;
};

// PERSEPHONE PATCH (ADR-0062): sets the microphone gain, in percent, for
// every live factory and for factories made later. False for a gain over
// 400 percent, which changes nothing, and false when a live factory has no
// audio processing module to take it (the gain is still kept for later
// factories).
bool set_capture_gain_percent(uint16_t percent);
// PERSEPHONE PATCH (ADR-0062 amendment of 2026-12-05): turns the adaptive
// digital gain controller (AGC2), which does the work of the automatic
// level, on or off for every live factory and for factories made later. Off
// at the start. False when a live factory has no audio processing module to
// take it (the choice is still kept for later factories).
bool set_capture_adaptive_level(bool on);
// PERSEPHONE PATCH (ADR-0062): the audio processing state of the oldest live
// factory, or `found == false` only when there is none. A factory with no
// audio processing module of its own is found, with `module == false`. In
// the call worker that is LiveKit's one runtime factory, which every room
// shares.
CaptureProcessing capture_processing_state();

std::shared_ptr<PeerConnectionFactory> create_peer_connection_factory();
std::shared_ptr<PeerConnectionFactory>
create_peer_connection_factory_with_zero_playout_delay();
std::shared_ptr<PeerConnectionFactory>
create_peer_connection_factory_with_options(bool zero_playout_delay,
                                            bool enable_warp);
}  // namespace livekit_ffi
