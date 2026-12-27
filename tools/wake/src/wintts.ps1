# Windows' own voices (a third engine, never trained on): the phrase and
# near misses, at several speeds and pitches. Writes wintts/{pos,neg}_*.wav.
param([string]$Out = "$PSScriptRoot\..\wintts")
Add-Type -AssemblyName System.Speech
$s = New-Object System.Speech.Synthesis.SpeechSynthesizer
$fmt = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono)
if (-not $env:WAKE_WORDS -or -not $env:WAKE_NEAR) { throw "Set WAKE_WORDS and WAKE_NEAR first" }
$pos = @($env:WAKE_WORDS, "${env:WAKE_WORDS}!", "${env:WAKE_WORDS}?")
$neg = $env:WAKE_NEAR.Split('|')
$rates = @(-2, 0, 2, 4, 6)
$pitches = @("x-low", "low", "medium", "high")
$i = 0
foreach ($v in @("Microsoft Zira Desktop", "Microsoft David Desktop")) {
  $s.SelectVoice($v)
  foreach ($r in $rates) {
    foreach ($p in $pitches) {
      foreach ($kind in @("pos", "neg")) {
        $list = if ($kind -eq "pos") { $pos } else { $neg }
        $t = [System.Security.SecurityElement]::Escape($list[$i % $list.Count])
        $ssml = "<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'><prosody pitch='$p'>$t</prosody></speak>"
        $s.Rate = $r
        $f = Join-Path $Out ("{0}_{1:d3}.wav" -f $kind, $i)
        $s.SetOutputToWaveFile($f, $fmt)
        $s.SpeakSsml($ssml)
        $s.SetOutputToNull()
      }
      $i++
    }
  }
}
"$i pairs"
