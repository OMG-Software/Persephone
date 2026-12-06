/*
 * Copyright 2026 LiveKit, Inc.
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

#include "livekit/audio_device_controller.h"

#include <string>
#include <utility>

namespace livekit_ffi {

AudioDeviceController::AudioDeviceController(
    std::shared_ptr<RtcRuntime> rtc_runtime,
    webrtc::scoped_refptr<AdmProxy> adm_proxy)
    : rtc_runtime_(std::move(rtc_runtime)), adm_proxy_(std::move(adm_proxy)) {}

int16_t AudioDeviceController::playout_devices() const {
  return adm_proxy_->PlayoutDevices();
}

int16_t AudioDeviceController::recording_devices() const {
  return adm_proxy_->RecordingDevices();
}

rust::String AudioDeviceController::playout_device_name(uint16_t index) const {
  char name[webrtc::kAdmMaxDeviceNameSize] = {0};
  char guid[webrtc::kAdmMaxGuidSize] = {0};
  adm_proxy_->PlayoutDeviceName(index, name, guid);
  return rust::String(name);
}

rust::String AudioDeviceController::recording_device_name(uint16_t index) const {
  char name[webrtc::kAdmMaxDeviceNameSize] = {0};
  char guid[webrtc::kAdmMaxGuidSize] = {0};
  adm_proxy_->RecordingDeviceName(index, name, guid);
  return rust::String(name);
}

rust::String AudioDeviceController::playout_device_guid(uint16_t index) const {
  char name[webrtc::kAdmMaxDeviceNameSize] = {0};
  char guid[webrtc::kAdmMaxGuidSize] = {0};
  adm_proxy_->PlayoutDeviceName(index, name, guid);
  if (guid[0] != '\0') {
    return rust::String(guid);
  }
  // Linux PulseAudio/ALSA does not populate device GUIDs in WebRTC.
  // Synthesize an index-based identifier so callers can distinguish and select devices.
  return rust::String("index:" + std::to_string(index));
}

rust::String AudioDeviceController::recording_device_guid(uint16_t index) const {
  char name[webrtc::kAdmMaxDeviceNameSize] = {0};
  char guid[webrtc::kAdmMaxGuidSize] = {0};
  adm_proxy_->RecordingDeviceName(index, name, guid);
  if (guid[0] != '\0') {
    return rust::String(guid);
  }
  // Linux PulseAudio/ALSA does not populate device GUIDs in WebRTC.
  // Synthesize an index-based identifier so callers can distinguish and select devices.
  return rust::String("index:" + std::to_string(index));
}

// PERSEPHONE PATCH (ADR-0043 amendment of 2026-12-05): each selection here is
// the application's choice, so it goes to ChoosePlayoutDevice or
// ChooseRecordingDevice, which the voice engine's start keeps.
bool AudioDeviceController::set_playout_device(uint16_t index) const {
  return adm_proxy_->ChoosePlayoutDevice(index) == 0;
}

bool AudioDeviceController::set_recording_device(uint16_t index) const {
  return adm_proxy_->ChooseRecordingDevice(index) == 0;
}

bool AudioDeviceController::set_playout_device_by_guid(rust::String guid) const {
  // PERSEPHONE PATCH (ADR-0043 amendment of 2026-12-05): a choice by ID
  // takes only a device's own GUID, given to the proxy as it is, so no
  // index read in between can name another device. An `index:` ID names
  // whichever device has that index when it is read, and a name can belong
  // to another device, so neither is an identity: both are refused here.
  // Selection by index stays with set_playout_device. The proxy refuses a
  // GUID that no device or more than one device has.
  const std::string target_guid(guid.c_str());
  if (target_guid.empty() || target_guid.rfind("index:", 0) == 0) {
    return false;
  }
  if (adm_proxy_->ChoosePlayoutDeviceById(target_guid) == 0) {
    return true;
  }

#if defined(WEBRTC_IOS) || defined(WEBRTC_ANDROID)
  // On mobile platforms, device selection is a no-op (system handles routing),
  // so fall back to default device (index 0).
  if (adm_proxy_->PlayoutDevices() > 0) {
    return adm_proxy_->ChoosePlayoutDevice(0) == 0;
  }
#endif

  return false;
}

bool AudioDeviceController::set_recording_device_by_guid(rust::String guid) const {
  // PERSEPHONE PATCH (ADR-0043 amendment of 2026-12-05): a choice by ID
  // takes only a device's own GUID, given to the proxy as it is, so no
  // index read in between can name another device. An `index:` ID names
  // whichever device has that index when it is read, and a name can belong
  // to another device, so neither is an identity: both are refused here.
  // Selection by index stays with set_recording_device. The proxy refuses a
  // GUID that no device or more than one device has.
  const std::string target_guid(guid.c_str());
  if (target_guid.empty() || target_guid.rfind("index:", 0) == 0) {
    return false;
  }
  if (adm_proxy_->ChooseRecordingDeviceById(target_guid) == 0) {
    return true;
  }

#if defined(WEBRTC_IOS) || defined(WEBRTC_ANDROID)
  // On mobile platforms, device selection is a no-op (system handles routing),
  // so fall back to default device (index 0).
  if (adm_proxy_->RecordingDevices() > 0) {
    return adm_proxy_->ChooseRecordingDevice(0) == 0;
  }
#endif

  return false;
}

bool AudioDeviceController::stop_recording() const {
  return adm_proxy_->StopRecording() == 0;
}

bool AudioDeviceController::init_recording() const {
  return adm_proxy_->InitRecording() == 0;
}

bool AudioDeviceController::start_recording() const {
  return adm_proxy_->StartRecording() == 0;
}

bool AudioDeviceController::recording_is_initialized() const {
  return adm_proxy_->RecordingIsInitialized();
}

bool AudioDeviceController::stop_playout() const {
  return adm_proxy_->StopPlayout() == 0;
}

bool AudioDeviceController::init_playout() const {
  return adm_proxy_->InitPlayout() == 0;
}

bool AudioDeviceController::start_playout() const {
  return adm_proxy_->StartPlayout() == 0;
}

bool AudioDeviceController::playout_is_initialized() const {
  return adm_proxy_->PlayoutIsInitialized();
}

bool AudioDeviceController::builtin_aec_is_available() const {
  return adm_proxy_->BuiltInAECIsAvailable();
}

bool AudioDeviceController::builtin_agc_is_available() const {
  return adm_proxy_->BuiltInAGCIsAvailable();
}

bool AudioDeviceController::builtin_ns_is_available() const {
  return adm_proxy_->BuiltInNSIsAvailable();
}

bool AudioDeviceController::enable_builtin_aec(bool enable) const {
  return adm_proxy_->EnableBuiltInAEC(enable) == 0;
}

bool AudioDeviceController::enable_builtin_agc(bool enable) const {
  return adm_proxy_->EnableBuiltInAGC(enable) == 0;
}

bool AudioDeviceController::enable_builtin_ns(bool enable) const {
  return adm_proxy_->EnableBuiltInNS(enable) == 0;
}

void AudioDeviceController::set_adm_recording_enabled(bool enabled) const {
  adm_proxy_->set_recording_enabled(enabled);
}

bool AudioDeviceController::adm_recording_enabled() const {
  return adm_proxy_->recording_enabled();
}

void AudioDeviceController::set_adm_playout_enabled(bool enabled) const {
  adm_proxy_->set_playout_enabled(enabled);
}

bool AudioDeviceController::adm_playout_enabled() const {
  return adm_proxy_->playout_enabled();
}

bool AudioDeviceController::acquire_platform_adm() const {
  return adm_proxy_->AcquirePlatformAdm();
}

void AudioDeviceController::release_platform_adm() const {
  adm_proxy_->ReleasePlatformAdm();
}

int AudioDeviceController::platform_adm_ref_count() const {
  return adm_proxy_->platform_adm_ref_count();
}

bool AudioDeviceController::is_platform_adm_active() const {
  return adm_proxy_->is_platform_adm_active();
}

}  // namespace livekit_ffi
