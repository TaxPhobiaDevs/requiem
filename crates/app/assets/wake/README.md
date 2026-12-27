# Voice detection

`src/voice.rs` embeds these feature models. The classifier is optional.

- `melspectrogram.onnx`, `embedding_model.onnx`: openWakeWord's feature
  models (v0.5.1, https://github.com/dscripka/openWakeWord/releases), a
  re-implementation of Google's speech embedding model (Apache-2.0).
