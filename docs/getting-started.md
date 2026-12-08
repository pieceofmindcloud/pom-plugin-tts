# Text to Speech

Text to Speech gives the POM network voices. Every machine with the plugin
offers the voices it downloaded; the voice assistant (Jarvis), the panel and
any client of `POST /v1/audio/speech` speak through them.

## Download a voice

Open **Text to Speech** from the menu. Under **Voice packages**:

- **Kokoro v1.0 (multilingual)**, about 350 MB: many voices in Portuguese
  (Dora, Alex, Santa), English, Spanish, French, Italian and Chinese. The
  most natural, a little slower to speak.
- **Piper** packages, about 67 MB each: one voice per package, very fast.

Press **Download**. Only an administrator can download or delete. The engine
starts by itself once a package is installed; its badge turns to **engine
ready**.

## Try a voice

Under **Try a voice**, pick a voice, write a sentence (or keep the sample)
and press **Speak**. The text goes through the node, like any other call, so
this also checks that the network finds the voice.

## Use a voice

- **Jarvis**: in its settings, pick the voice under **Network voices**.
- **API**: `POST /v1/audio/speech` with `{"model": "tts-1", "input": "Olá!",
  "voice": "kokoro:pf_dora"}` answers a WAV file. `GET /v1/audio/voices` lists
  the voices.
