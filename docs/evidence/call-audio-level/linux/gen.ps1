Add-Type -AssemblyName System.Speech
$s = New-Object System.Speech.Synthesis.SpeechSynthesizer
$fmt = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(48000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono)
$s.SetOutputToWaveFile("$env:OUT\speech_raw.wav", $fmt)
$s.Rate = 0
$s.Speak("Today the weather is mild and cloudy. A light wind is coming from the west, and rain is likely by the evening. Tomorrow morning will be cooler, with clear skies and a few patches of fog near the river. The afternoon should stay dry, and the temperature will rise slowly toward the weekend. People who plan to walk in the hills should bring a warm coat and strong boots.")
$s.Dispose()
