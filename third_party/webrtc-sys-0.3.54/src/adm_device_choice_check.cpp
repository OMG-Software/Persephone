// PERSEPHONE PATCH (ADR-0043 amendment of 2026-12-05): a check of the device
// choice in AdmProxy against a fake platform module whose device list can
// change. It drives the proxy through the calls that the voice engine makes
// (`adm_helpers::Init`, then the stream starts), so a removed, refused,
// replaced or ambiguous chosen device can be tested without real devices.
// Nothing calls it except the call worker's tests. Not part of upstream
// webrtc-sys.

#include <cstddef>
#include <cstring>
#include <memory>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "api/environment/environment_factory.h"
#include "api/make_ref_counted.h"
#include "livekit/audio_device_controller.h"
#include "modules/audio_device/include/audio_device_default.h"
#include "rtc_base/synchronization/mutex.h"
#include "rtc_base/thread.h"

namespace livekit_ffi {
namespace {

using webrtc::AudioDeviceModule;

struct FakeDevice {
  std::string name;
  std::string guid;
};

enum Kind { kPlayout = 0, kRecording = 1 };

// One direction of the fake module: its list, what is selected and what
// was opened. A selection by index stays on that index when the list
// changes, as in the platform modules, so a stale index opens whichever
// device has it now.
struct Side {
  std::vector<FakeDevice> devices;
  std::optional<uint16_t> refused;
  std::optional<uint16_t> selected;
  bool selected_default = false;
  int selections = 0;
  bool initialized = false;
  bool started = false;
  int inits = 0;
  std::string opened;
  // Devices still to come during a selection or an open (see
  // ChangeDuringSelection, ChangeDuringOpen, AddDuringSelection and
  // AddDuringOpen).
  int changes = 0;
  int open_changes = 0;
  int plugged = 0;
  std::optional<FakeDevice> added;
  std::optional<FakeDevice> open_added;
};

class ListedFakeAdm
    : public webrtc::webrtc_impl::AudioDeviceModuleDefault<AudioDeviceModule> {
 public:
  ListedFakeAdm(std::vector<FakeDevice> speakers,
                std::vector<FakeDevice> microphones) {
    sides_[kPlayout].devices = std::move(speakers);
    sides_[kRecording].devices = std::move(microphones);
  }

  // Changes made by the check, between the proxy's calls.
  void Remove(Kind kind, size_t index) {
    webrtc::MutexLock lock(&mutex_);
    auto& devices = sides_[kind].devices;
    devices.erase(devices.begin() + static_cast<std::ptrdiff_t>(index));
  }
  void Add(Kind kind, FakeDevice device) {
    webrtc::MutexLock lock(&mutex_);
    sides_[kind].devices.push_back(std::move(device));
  }
  void Refuse(Kind kind, uint16_t index) {
    webrtc::MutexLock lock(&mutex_);
    sides_[kind].refused = index;
  }
  // In each of the next `times` selections by index, a device comes first
  // at the top of the list, as when libwebrtc's Windows module lists the
  // endpoints again in Set*Device(index): the index then names another
  // device.
  void ChangeDuringSelection(Kind kind, int times) {
    webrtc::MutexLock lock(&mutex_);
    sides_[kind].changes = times;
  }
  // The same in each of the next `times` opens, as when libwebrtc's Windows
  // module lists the endpoints again in InitPlayout and InitRecording
  // (InitSpeakerLocked, InitMicrophoneLocked) and opens the device at the
  // selected index in its new list.
  void ChangeDuringOpen(Kind kind, int times) {
    webrtc::MutexLock lock(&mutex_);
    sides_[kind].open_changes = times;
  }
  // In the next selection by index, or the next open, `device` joins the
  // end of the list.
  void AddDuringSelection(Kind kind, FakeDevice device) {
    webrtc::MutexLock lock(&mutex_);
    sides_[kind].added = std::move(device);
  }
  void AddDuringOpen(Kind kind, FakeDevice device) {
    webrtc::MutexLock lock(&mutex_);
    sides_[kind].open_added = std::move(device);
  }
  Side Read(Kind kind) const {
    webrtc::MutexLock lock(&mutex_);
    return sides_[kind];
  }

  int16_t PlayoutDevices() override { return Count(kPlayout); }
  int16_t RecordingDevices() override { return Count(kRecording); }
  int32_t PlayoutDeviceName(uint16_t index,
                            char name[webrtc::kAdmMaxDeviceNameSize],
                            char guid[webrtc::kAdmMaxGuidSize]) override {
    return Name(kPlayout, index, name, guid);
  }
  int32_t RecordingDeviceName(uint16_t index,
                              char name[webrtc::kAdmMaxDeviceNameSize],
                              char guid[webrtc::kAdmMaxGuidSize]) override {
    return Name(kRecording, index, name, guid);
  }
  int32_t SetPlayoutDevice(uint16_t index) override {
    return Select(kPlayout, index);
  }
  int32_t SetPlayoutDevice(WindowsDeviceType) override {
    return SelectDefault(kPlayout);
  }
  int32_t SetRecordingDevice(uint16_t index) override {
    return Select(kRecording, index);
  }
  int32_t SetRecordingDevice(WindowsDeviceType) override {
    return SelectDefault(kRecording);
  }
  int32_t InitPlayout() override { return Open(kPlayout); }
  int32_t InitRecording() override { return Open(kRecording); }
  bool PlayoutIsInitialized() const override { return Initialized(kPlayout); }
  bool RecordingIsInitialized() const override {
    return Initialized(kRecording);
  }
  int32_t StartPlayout() override { return Start(kPlayout); }
  int32_t StartRecording() override { return Start(kRecording); }
  int32_t StopPlayout() override { return Stop(kPlayout); }
  int32_t StopRecording() override { return Stop(kRecording); }
  bool Playing() const override { return Read(kPlayout).started; }
  bool Recording() const override { return Read(kRecording).started; }

 private:
  // One change that is due: a new device at the top of the list, and a
  // device that joins its end.
  static void Change(Side& side,
                     int& changes,
                     std::optional<FakeDevice>& added) {
    if (changes > 0) {
      --changes;
      ++side.plugged;
      side.devices.insert(
          side.devices.begin(),
          {"Plugged", "{p" + std::to_string(side.plugged) + "}"});
    }
    if (added) {
      side.devices.push_back(std::move(*added));
      added.reset();
    }
  }
  int16_t Count(Kind kind) const {
    webrtc::MutexLock lock(&mutex_);
    return static_cast<int16_t>(sides_[kind].devices.size());
  }
  int32_t Name(Kind kind, uint16_t index, char* name, char* guid) const {
    webrtc::MutexLock lock(&mutex_);
    const auto& devices = sides_[kind].devices;
    if (index >= devices.size()) {
      return -1;
    }
    std::strncpy(name, devices[index].name.c_str(),
                 webrtc::kAdmMaxDeviceNameSize - 1);
    std::strncpy(guid, devices[index].guid.c_str(),
                 webrtc::kAdmMaxGuidSize - 1);
    return 0;
  }
  int32_t Select(Kind kind, uint16_t index) {
    webrtc::MutexLock lock(&mutex_);
    Side& side = sides_[kind];
    if (!side.initialized) {
      Change(side, side.changes, side.added);
    }
    if (side.initialized || index >= side.devices.size() ||
        side.refused == index) {
      return -1;
    }
    side.selected = index;
    side.selected_default = false;
    ++side.selections;
    return 0;
  }
  int32_t SelectDefault(Kind kind) {
    webrtc::MutexLock lock(&mutex_);
    Side& side = sides_[kind];
    if (side.initialized) {
      return -1;
    }
    side.selected.reset();
    side.selected_default = true;
    ++side.selections;
    return 0;
  }
  int32_t Open(Kind kind) {
    webrtc::MutexLock lock(&mutex_);
    Side& side = sides_[kind];
    if (side.initialized) {
      return 0;
    }
    Change(side, side.open_changes, side.open_added);
    if (side.selected_default) {
      side.opened = "default";
    } else if (side.selected && *side.selected < side.devices.size()) {
      const FakeDevice& device = side.devices[*side.selected];
      side.opened = device.guid.empty() ? device.name : device.guid;
    } else {
      return -1;
    }
    side.initialized = true;
    ++side.inits;
    return 0;
  }
  bool Initialized(Kind kind) const {
    webrtc::MutexLock lock(&mutex_);
    return sides_[kind].initialized;
  }
  int32_t Start(Kind kind) {
    webrtc::MutexLock lock(&mutex_);
    Side& side = sides_[kind];
    if (!side.initialized) {
      return -1;
    }
    side.started = true;
    return 0;
  }
  int32_t Stop(Kind kind) {
    webrtc::MutexLock lock(&mutex_);
    sides_[kind].started = false;
    sides_[kind].initialized = false;
    return 0;
  }

  mutable webrtc::Mutex mutex_;
  Side sides_[2];
};

// The synthetic module asks for playout data while it plays. As in WebRTC's
// AudioDeviceBuffer, `bytes_per_sample` is the size of one frame (all
// channels), so the buffer holds `samples * bytes_per_sample` bytes.
class SilentTransport : public webrtc::AudioTransport {
 public:
  int32_t RecordedDataIsAvailable(const void*, size_t, size_t, size_t,
                                  uint32_t, uint32_t, int32_t, uint32_t, bool,
                                  uint32_t&) override {
    return 0;
  }
  int32_t NeedMorePlayData(size_t samples, size_t bytes_per_sample,
                           size_t /*channels*/, uint32_t, void* audio,
                           size_t& samples_out, int64_t* elapsed_time_ms,
                           int64_t* ntp_time_ms) override {
    std::memset(audio, 0, samples * bytes_per_sample);
    samples_out = samples;
    *elapsed_time_ms = -1;
    *ntp_time_ms = -1;
    return 0;
  }
  void PullRenderData(int, int, size_t, size_t, void*, int64_t*,
                      int64_t*) override {}
};

// A worker thread, a fake platform module and a proxy that uses it. The
// proxy goes first, then the transport it calls, then the thread.
class Bench {
 public:
  Bench(std::vector<FakeDevice> speakers, std::vector<FakeDevice> microphones)
      : worker_(webrtc::Thread::Create()),
        fake_(webrtc::make_ref_counted<ListedFakeAdm>(std::move(speakers),
                                                      std::move(microphones))) {
    worker_->SetName("persephone-adm-check", nullptr);
    worker_->Start();
    const webrtc::Environment env = webrtc::CreateEnvironment();
    webrtc::scoped_refptr<AudioDeviceModule> fake = fake_;
    proxy_ = worker_->BlockingCall([&] {
      return webrtc::make_ref_counted<AdmProxy>(env, worker_.get(), [fake] {
        return fake;
      });
    });
    proxy_->RegisterAudioCallback(&transport_);
  }
  ~Bench() {
    proxy_->StopPlayout();
    proxy_->StopRecording();
    proxy_ = nullptr;
    worker_->Stop();
  }
  AdmProxy& proxy() { return *proxy_; }
  ListedFakeAdm& fake() { return *fake_; }

 private:
  std::unique_ptr<webrtc::Thread> worker_;
  SilentTransport transport_;
  webrtc::scoped_refptr<ListedFakeAdm> fake_;
  webrtc::scoped_refptr<AdmProxy> proxy_;
};

#define CHECK_THAT(condition, failure) \
  do {                                 \
    if (!(condition)) {                \
      return std::string(failure);     \
    }                                  \
  } while (0)

// What the voice engine's start does (`adm_helpers::Init`): its defaults.
std::string EngineStarts(AdmProxy& proxy) {
  CHECK_THAT(proxy.SetPlayoutDevice(
                 AudioDeviceModule::kDefaultCommunicationDevice) == 0 &&
                 proxy.SetPlayoutDevice(uint16_t{0}) == 0,
             "the engine's speaker selection was refused");
  CHECK_THAT(proxy.SetRecordingDevice(
                 AudioDeviceModule::kDefaultCommunicationDevice) == 0 &&
                 proxy.SetRecordingDevice(uint16_t{0}) == 0,
             "the engine's microphone selection was refused");
  return {};
}

std::string NoPlatformModule() {
  Bench bench({{"Speaker A", "{a}"}}, {{"Mic A", "{ma}"}});
  AdmProxy& proxy = bench.proxy();
  CHECK_THAT(proxy.ChoosePlayoutDevice(0) != 0 &&
                 proxy.ChooseRecordingDevice(0) != 0,
             "a choice was taken with no platform module to name it");
  return {};
}

std::string GoneBeforeTheEngineStarts() {
  Bench bench({{"Speaker A", "{a}"}, {"Speaker B", "{b}"}, {"Speaker C", "{c}"}},
              {{"Mic A", "{ma}"}, {"Mic B", "{mb}"}});
  AdmProxy& proxy = bench.proxy();
  ListedFakeAdm& fake = bench.fake();
  CHECK_THAT(proxy.AcquirePlatformAdm(), "the platform module was not made");
  proxy.set_playout_enabled(true);
  proxy.set_recording_enabled(true);
  CHECK_THAT(proxy.ChoosePlayoutDevice(1) == 0, "speaker B was not chosen");
  CHECK_THAT(proxy.ChooseRecordingDevice(1) == 0, "mic B was not chosen");
  fake.Remove(kPlayout, 1);
  fake.Remove(kRecording, 1);
  const std::string engine = EngineStarts(proxy);
  CHECK_THAT(engine.empty(), engine);
  CHECK_THAT(!fake.Read(kPlayout).selected_default &&
                 fake.Read(kPlayout).selections == 1,
             "the engine's default reached the speaker side");
  CHECK_THAT(!fake.Read(kRecording).selected_default &&
                 fake.Read(kRecording).selections == 1,
             "the engine's default reached the microphone side");
  CHECK_THAT(proxy.InitPlayout() != 0 && proxy.StartPlayout() != 0,
             "playout started with the chosen speaker gone");
  CHECK_THAT(proxy.InitRecording() != 0 && proxy.StartRecording() != 0,
             "recording started with the chosen microphone gone");
  // The switch to the synthetic module and back starts nothing either.
  proxy.ReleasePlatformAdm();
  CHECK_THAT(proxy.AcquirePlatformAdm(), "the platform module came back");
  CHECK_THAT(fake.Read(kPlayout).inits == 0 && fake.Read(kRecording).inits == 0,
             "a stream opened on another device");
  // The chosen devices come back at other indexes: found by their IDs.
  fake.Add(kPlayout, {"Speaker B", "{b}"});
  fake.Add(kRecording, {"Mic B", "{mb}"});
  CHECK_THAT(proxy.InitPlayout() == 0 && fake.Read(kPlayout).opened == "{b}",
             "speaker B was not opened at its new index");
  CHECK_THAT(proxy.InitRecording() == 0 &&
                 fake.Read(kRecording).opened == "{mb}",
             "mic B was not opened at its new index");
  proxy.StopPlayout();
  proxy.StopRecording();
  proxy.ReleasePlatformAdm();
  return {};
}

std::string Refused() {
  Bench bench({{"Speaker A", "{a}"}, {"Speaker B", "{b}"}},
              {{"Mic A", "{ma}"}, {"Mic B", "{mb}"}});
  AdmProxy& proxy = bench.proxy();
  ListedFakeAdm& fake = bench.fake();
  CHECK_THAT(proxy.AcquirePlatformAdm(), "the platform module was not made");
  proxy.set_playout_enabled(true);
  proxy.set_recording_enabled(true);
  CHECK_THAT(proxy.ChoosePlayoutDevice(1) == 0 &&
                 proxy.ChooseRecordingDevice(1) == 0,
             "the devices were not chosen");
  fake.Refuse(kPlayout, 1);
  fake.Refuse(kRecording, 1);
  const std::string engine = EngineStarts(proxy);
  CHECK_THAT(engine.empty(), engine);
  CHECK_THAT(proxy.InitPlayout() != 0 && proxy.InitRecording() != 0,
             "a stream opened on a refused device");
  CHECK_THAT(fake.Read(kPlayout).inits == 0 && fake.Read(kRecording).inits == 0,
             "a stream opened on another device");
  proxy.ReleasePlatformAdm();
  return {};
}

// The ID is the GUID. A device with no GUID has only its name, which
// another device can have after it leaves, so it is never chosen. A GUID
// that two listed devices have identifies neither.
std::string IdentityIsTheGuid() {
  Bench bench({{"USB", ""}, {"Other", ""}, {"Speaker", "{s}"},
               {"Speaker", "{s}"}, {"Speaker", "{t}"}},
              {{"Mic", ""}, {"Headset", "{h1}"}, {"Headset", "{h2}"}});
  AdmProxy& proxy = bench.proxy();
  ListedFakeAdm& fake = bench.fake();
  CHECK_THAT(proxy.AcquirePlatformAdm(), "the platform module was not made");
  proxy.set_playout_enabled(true);
  proxy.set_recording_enabled(true);
  CHECK_THAT(proxy.ChoosePlayoutDevice(0) != 0 &&
                 proxy.ChoosePlayoutDevice(1) != 0 &&
                 proxy.ChooseRecordingDevice(0) != 0,
             "a device with no GUID was chosen");
  CHECK_THAT(proxy.ChoosePlayoutDevice(2) != 0 &&
                 proxy.ChoosePlayoutDevice(3) != 0,
             "a GUID that two devices share was chosen");
  CHECK_THAT(proxy.ChoosePlayoutDevice(4) == 0, "a unique GUID was refused");
  // Two names alike with their own GUIDs are two devices.
  CHECK_THAT(proxy.ChooseRecordingDevice(1) == 0,
             "a device with its own GUID was refused");
  // The chosen headset leaves, and another one of the same name comes:
  // it is not the chosen device. A second device gets the chosen
  // speaker's GUID.
  fake.Remove(kRecording, 1);
  fake.Add(kRecording, {"Headset", "{h3}"});
  fake.Add(kPlayout, {"Speaker", "{t}"});
  const std::string engine = EngineStarts(proxy);
  CHECK_THAT(engine.empty(), engine);
  CHECK_THAT(proxy.InitRecording() != 0 && fake.Read(kRecording).inits == 0,
             "a headset of the same name opened in place of the chosen one");
  CHECK_THAT(proxy.InitPlayout() != 0 && fake.Read(kPlayout).inits == 0,
             "a speaker opened while two devices had the chosen GUID");
  // The chosen headset comes back, and the chosen GUID is unique again.
  fake.Add(kRecording, {"Headset", "{h1}"});
  fake.Remove(kPlayout, 5);
  CHECK_THAT(proxy.InitRecording() == 0 &&
                 fake.Read(kRecording).opened == "{h1}",
             "the chosen headset did not open when it came back");
  CHECK_THAT(proxy.InitPlayout() == 0 && fake.Read(kPlayout).opened == "{t}",
             "the chosen speaker did not open once its GUID was unique");
  proxy.StopPlayout();
  proxy.StopRecording();
  proxy.ReleasePlatformAdm();
  return {};
}

// A stream that opened on the chosen device and stopped is checked again
// before it starts again. The module clears its initialized state when the
// stream stops, as libwebrtc's Windows module does, so a chosen device that
// left in between opens nothing: not at the switch back from the synthetic
// module, and not at the voice engine's next start. The module's stale
// index then names device C.
std::string GoneAfterTheStreamStopped() {
  Bench bench({{"Speaker A", "{a}"}, {"Speaker B", "{b}"}, {"Speaker C", "{c}"}},
              {{"Mic A", "{ma}"}, {"Mic B", "{mb}"}, {"Mic C", "{mc}"}});
  AdmProxy& proxy = bench.proxy();
  ListedFakeAdm& fake = bench.fake();
  CHECK_THAT(proxy.AcquirePlatformAdm(), "the platform module was not made");
  proxy.set_playout_enabled(true);
  proxy.set_recording_enabled(true);
  CHECK_THAT(proxy.ChoosePlayoutDevice(1) == 0 &&
                 proxy.ChooseRecordingDevice(1) == 0,
             "the devices were not chosen");
  std::string engine = EngineStarts(proxy);
  CHECK_THAT(engine.empty(), engine);
  CHECK_THAT(proxy.InitPlayout() == 0 && proxy.StartPlayout() == 0 &&
                 fake.Read(kPlayout).opened == "{b}",
             "speaker B did not play");
  CHECK_THAT(proxy.InitRecording() == 0 && proxy.StartRecording() == 0 &&
                 fake.Read(kRecording).opened == "{mb}",
             "mic B did not record");
  // Playout goes to the synthetic module, the speaker leaves, and playout
  // comes back to the platform module.
  proxy.set_playout_enabled(false);
  fake.Remove(kPlayout, 1);
  proxy.set_playout_enabled(true);
  CHECK_THAT(!fake.Read(kPlayout).started && fake.Read(kPlayout).inits == 1,
             "playout started again with the chosen speaker gone");
  // The voice engine stops, the microphone leaves, and the engine starts
  // again.
  proxy.StopPlayout();
  proxy.StopRecording();
  fake.Remove(kRecording, 1);
  engine = EngineStarts(proxy);
  CHECK_THAT(engine.empty(), engine);
  CHECK_THAT(proxy.InitPlayout() != 0 && proxy.InitRecording() != 0,
             "a stream started again with its chosen device gone");
  CHECK_THAT(fake.Read(kPlayout).inits == 1 &&
                 fake.Read(kRecording).inits == 1 &&
                 !fake.Read(kRecording).started,
             "a stream opened on another device");
  proxy.ReleasePlatformAdm();
  return {};
}

// A device that comes while the module selects an index moves the chosen
// device to another index. The proxy reads the ID again after each
// selection and selects again, so the chosen device opens, or nothing does.
// A choice by ID keeps the ID asked for.
std::string ListChangesDuringTheSelection() {
  Bench bench({{"Speaker A", "{a}"}, {"Speaker B", "{b}"}},
              {{"Mic A", "{ma}"}, {"Mic B", "{mb}"}});
  AdmProxy& proxy = bench.proxy();
  ListedFakeAdm& fake = bench.fake();
  CHECK_THAT(proxy.AcquirePlatformAdm(), "the platform module was not made");
  proxy.set_playout_enabled(true);
  proxy.set_recording_enabled(true);
  CHECK_THAT(proxy.ChoosePlayoutDeviceById("") != 0 &&
                 proxy.ChoosePlayoutDeviceById("{gone}") != 0 &&
                 proxy.ChooseRecordingDeviceById("") != 0 &&
                 proxy.ChooseRecordingDeviceById("{gone}") != 0,
             "an empty or unknown ID was chosen");
  // One device comes during the choice itself.
  fake.ChangeDuringSelection(kPlayout, 1);
  fake.ChangeDuringSelection(kRecording, 1);
  CHECK_THAT(proxy.ChoosePlayoutDeviceById("{b}") == 0 &&
                 proxy.ChooseRecordingDeviceById("{mb}") == 0,
             "the devices were not chosen by their IDs");
  std::string engine = EngineStarts(proxy);
  CHECK_THAT(engine.empty(), engine);
  // One device comes during the selection before each stream starts.
  fake.ChangeDuringSelection(kPlayout, 1);
  fake.ChangeDuringSelection(kRecording, 1);
  CHECK_THAT(proxy.InitPlayout() == 0 && fake.Read(kPlayout).opened == "{b}",
             "another speaker opened when the list changed during the "
             "selection");
  CHECK_THAT(proxy.InitRecording() == 0 &&
                 fake.Read(kRecording).opened == "{mb}",
             "another microphone opened when the list changed during the "
             "selection");
  proxy.StopPlayout();
  proxy.StopRecording();
  // A device comes during every selection: nothing opens.
  fake.ChangeDuringSelection(kPlayout, 10);
  fake.ChangeDuringSelection(kRecording, 10);
  CHECK_THAT(proxy.InitPlayout() != 0 && proxy.InitRecording() != 0,
             "a stream opened while the list changed during every selection");
  CHECK_THAT(fake.Read(kPlayout).inits == 1 &&
                 fake.Read(kRecording).inits == 1,
             "a stream opened on another device");
  proxy.ReleasePlatformAdm();
  return {};
}

// A device that comes while the module opens a stream moves the chosen
// device to another index, and the module opens the device at the selected
// index in its new list. The proxy finds the chosen device again after the
// init, stops the stream when it moved, and selects and inits again, so
// the chosen device opens, or nothing stays open.
std::string ListChangesDuringTheInit() {
  Bench bench({{"Speaker A", "{a}"}, {"Speaker B", "{b}"}},
              {{"Mic A", "{ma}"}, {"Mic B", "{mb}"}});
  AdmProxy& proxy = bench.proxy();
  ListedFakeAdm& fake = bench.fake();
  CHECK_THAT(proxy.AcquirePlatformAdm(), "the platform module was not made");
  proxy.set_playout_enabled(true);
  proxy.set_recording_enabled(true);
  CHECK_THAT(proxy.ChoosePlayoutDevice(1) == 0 &&
                 proxy.ChooseRecordingDevice(1) == 0,
             "the devices were not chosen");
  std::string engine = EngineStarts(proxy);
  CHECK_THAT(engine.empty(), engine);
  // One device comes during the first init of each stream.
  fake.ChangeDuringOpen(kPlayout, 1);
  fake.ChangeDuringOpen(kRecording, 1);
  CHECK_THAT(proxy.InitPlayout() == 0 && fake.Read(kPlayout).initialized &&
                 fake.Read(kPlayout).opened == "{b}",
             "another speaker stayed open when the list changed during the "
             "init");
  CHECK_THAT(proxy.InitRecording() == 0 &&
                 fake.Read(kRecording).initialized &&
                 fake.Read(kRecording).opened == "{mb}",
             "another microphone stayed open when the list changed during "
             "the init");
  CHECK_THAT(proxy.StartPlayout() == 0 && proxy.StartRecording() == 0,
             "the chosen devices did not start");
  proxy.StopPlayout();
  proxy.StopRecording();
  // A device comes during every init: nothing stays open.
  fake.ChangeDuringOpen(kPlayout, 10);
  fake.ChangeDuringOpen(kRecording, 10);
  CHECK_THAT(proxy.InitPlayout() != 0 && proxy.InitRecording() != 0,
             "a stream opened while the list changed during every init");
  CHECK_THAT(!fake.Read(kPlayout).initialized &&
                 !fake.Read(kRecording).initialized,
             "a stream stayed open on another device");
  CHECK_THAT(proxy.StartPlayout() != 0 && proxy.StartRecording() != 0 &&
                 !fake.Read(kPlayout).started &&
                 !fake.Read(kRecording).started,
             "a stream started on another device");
  proxy.ReleasePlatformAdm();
  return {};
}

// A second device that gets the chosen GUID while the module selects or
// opens: the GUID is no longer unique, so nothing is chosen and nothing
// stays open, also when the module opened the chosen device itself.
std::string SecondDeviceGetsTheChosenGuid() {
  Bench bench({{"Speaker A", "{a}"}, {"Speaker B", "{b}"}},
              {{"Mic A", "{ma}"}, {"Mic B", "{mb}"}});
  AdmProxy& proxy = bench.proxy();
  ListedFakeAdm& fake = bench.fake();
  CHECK_THAT(proxy.AcquirePlatformAdm(), "the platform module was not made");
  proxy.set_playout_enabled(true);
  proxy.set_recording_enabled(true);
  fake.AddDuringSelection(kPlayout, {"Speaker B2", "{b}"});
  fake.AddDuringSelection(kRecording, {"Mic B2", "{mb}"});
  CHECK_THAT(proxy.ChoosePlayoutDeviceById("{b}") != 0 &&
                 proxy.ChooseRecordingDeviceById("{mb}") != 0,
             "a device was chosen while a second device got its GUID");
  fake.Remove(kPlayout, 2);
  fake.Remove(kRecording, 2);
  CHECK_THAT(proxy.ChoosePlayoutDeviceById("{b}") == 0 &&
                 proxy.ChooseRecordingDeviceById("{mb}") == 0,
             "the devices were not chosen by their IDs");
  std::string engine = EngineStarts(proxy);
  CHECK_THAT(engine.empty(), engine);
  // During the selection before each stream starts.
  fake.AddDuringSelection(kPlayout, {"Speaker B2", "{b}"});
  fake.AddDuringSelection(kRecording, {"Mic B2", "{mb}"});
  CHECK_THAT(proxy.InitPlayout() != 0 && proxy.InitRecording() != 0,
             "a stream opened while a second device got its GUID");
  CHECK_THAT(fake.Read(kPlayout).inits == 0 && fake.Read(kRecording).inits == 0,
             "a stream opened while a second device got its GUID");
  fake.Remove(kPlayout, 2);
  fake.Remove(kRecording, 2);
  // During the init: the module opens the chosen device, but its GUID is
  // no longer unique.
  fake.AddDuringOpen(kPlayout, {"Speaker B2", "{b}"});
  fake.AddDuringOpen(kRecording, {"Mic B2", "{mb}"});
  CHECK_THAT(proxy.InitPlayout() != 0 && proxy.InitRecording() != 0,
             "a stream stayed open while a second device got its GUID");
  CHECK_THAT(!fake.Read(kPlayout).initialized &&
                 !fake.Read(kRecording).initialized,
             "a stream stayed open while a second device got its GUID");
  // The second device leaves: the chosen devices open.
  fake.Remove(kPlayout, 2);
  fake.Remove(kRecording, 2);
  CHECK_THAT(proxy.InitPlayout() == 0 && fake.Read(kPlayout).opened == "{b}" &&
                 proxy.InitRecording() == 0 &&
                 fake.Read(kRecording).opened == "{mb}",
             "the chosen devices did not open when their GUIDs were unique "
             "again");
  proxy.StopPlayout();
  proxy.StopRecording();
  proxy.ReleasePlatformAdm();
  return {};
}

// A chosen microphone that leaves while it records, then the switches that
// change whether the platform module records: recording off and on, and
// the platform module released and taken again, also after a failed start
// of the engine that leaves the proxy's recording flag set. No switch
// starts a stream, though the module's stale index now names mic C; the
// microphone opens again when it comes back.
std::string MicrophoneGoneWhileRecording() {
  Bench bench({{"Speaker A", "{a}"}},
              {{"Mic A", "{ma}"}, {"Mic B", "{mb}"}, {"Mic C", "{mc}"}});
  AdmProxy& proxy = bench.proxy();
  ListedFakeAdm& fake = bench.fake();
  CHECK_THAT(proxy.AcquirePlatformAdm(), "the platform module was not made");
  proxy.set_recording_enabled(true);
  CHECK_THAT(proxy.ChooseRecordingDevice(1) == 0, "mic B was not chosen");
  std::string engine = EngineStarts(proxy);
  CHECK_THAT(engine.empty(), engine);
  CHECK_THAT(proxy.InitRecording() == 0 && proxy.StartRecording() == 0 &&
                 fake.Read(kRecording).opened == "{mb}",
             "mic B did not record");
  fake.Remove(kRecording, 1);
  proxy.set_recording_enabled(false);
  proxy.set_recording_enabled(true);
  CHECK_THAT(!fake.Read(kRecording).started &&
                 fake.Read(kRecording).inits == 1,
             "recording started again with the chosen microphone gone");
  // The engine starts recording again: the start fails, and the proxy's
  // recording flag stays set.
  CHECK_THAT(proxy.InitRecording() != 0 && proxy.StartRecording() != 0,
             "recording started with the chosen microphone gone");
  proxy.ReleasePlatformAdm();
  CHECK_THAT(proxy.AcquirePlatformAdm(), "the platform module came back");
  CHECK_THAT(proxy.InitRecording() != 0 && proxy.StartRecording() != 0,
             "recording started with the chosen microphone gone");
  proxy.set_recording_enabled(false);
  proxy.set_recording_enabled(true);
  CHECK_THAT(!fake.Read(kRecording).started &&
                 fake.Read(kRecording).inits == 1,
             "a switch opened another microphone");
  // Mic B comes back at another index: found by its ID.
  fake.Add(kRecording, {"Mic B", "{mb}"});
  CHECK_THAT(proxy.InitRecording() == 0 && proxy.StartRecording() == 0 &&
                 fake.Read(kRecording).opened == "{mb}",
             "mic B was not opened at its new index");
  proxy.StopRecording();
  proxy.ReleasePlatformAdm();
  return {};
}

std::string NoChoice() {
  Bench bench({{"Speaker A", "{a}"}}, {{"Mic A", "{ma}"}});
  AdmProxy& proxy = bench.proxy();
  ListedFakeAdm& fake = bench.fake();
  CHECK_THAT(proxy.AcquirePlatformAdm(), "the platform module was not made");
  proxy.set_playout_enabled(true);
  CHECK_THAT(proxy.SetPlayoutDevice(
                 AudioDeviceModule::kDefaultCommunicationDevice) == 0,
             "the engine's default was refused");
  CHECK_THAT(proxy.InitPlayout() == 0 && fake.Read(kPlayout).opened == "default",
             "with no choice, the engine's default did not apply");
  proxy.StopPlayout();
  proxy.ReleasePlatformAdm();
  return {};
}

#undef CHECK_THAT

}  // namespace

rust::String adm_device_choice_check() {
  for (auto check : {NoPlatformModule, GoneBeforeTheEngineStarts, Refused,
                     IdentityIsTheGuid, GoneAfterTheStreamStopped,
                     ListChangesDuringTheSelection, ListChangesDuringTheInit,
                     SecondDeviceGetsTheChosenGuid,
                     MicrophoneGoneWhileRecording, NoChoice}) {
    std::string failure = check();
    if (!failure.empty()) {
      return rust::String(failure);
    }
  }
  return rust::String();
}

}  // namespace livekit_ffi
