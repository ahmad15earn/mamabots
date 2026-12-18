Add-Type -AssemblyName System.Speech
$culture = New-Object System.Globalization.CultureInfo('en-US')
$engine = New-Object System.Speech.Recognition.SpeechRecognitionEngine($culture)
$engine.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar))
$engine.SetInputToDefaultAudioDevice()
while ($true) {
    $result = $engine.Recognize()
    if ($result -and $result.Text) {
        [Console]::Out.WriteLine($result.Text)
        [Console]::Out.Flush()
    }
}
