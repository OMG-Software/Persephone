# MediaPipe Selfie Segmenter (landscape), ONNX

The call worker embeds `model.onnx` with `include_bytes!`. It makes the person
mask for the background effects (ADR-0068, `crates/call-worker/src/segmenter.rs`).
The worker opens no file for it. This folder is not a workspace member.

| Item | Value |
| --- | --- |
| Source repository | `onnx-community/mediapipe_selfie_segmentation_landscape` on Hugging Face |
| Revision | `2497d5bec26c626c7b3c4edc6e1fefc21b64f6c3` (last change 7 March 2025) |
| Download URL | <https://huggingface.co/onnx-community/mediapipe_selfie_segmentation_landscape/resolve/2497d5bec26c626c7b3c4edc6e1fefc21b64f6c3/onnx/model.onnx> |
| File in the repository | `onnx/model.onnx` (float32) |
| Downloaded | 30 November 2026, with the owner's approval of the same day |
| Size | 462338 bytes |
| SHA-256 | `7a0adcfdb1715d3b0ff0f61486d8a181c33f4a208343a5abfccbc6540e872d24` |
| Licence | Apache-2.0 (see below) |

No other file of that repository was downloaded. The model card (`README.md` of
the repository) was read for the licence and the usage.

## Licence

The model card names the licence in its metadata (`license: apache-2.0`, and the
tag `license:apache-2.0`). The repository lists these files only: `.gitattributes`,
`README.md`, `config.json`, `preprocessor_config.json` and `onnx/model*.onnx`.
It has no licence file and no NOTICE file. `LICENSE` in this folder is the
standard Apache-2.0 text. It was copied from `LICENSE-APACHE` in the
`tract-onnx` 0.23.10 crate, not from the model's authors. The model card gives
no copyright line, and none is invented here. The release notices
(`tools/release.py append-notice`) add `LICENSE` to every bundle that ships the
call worker.

## Why the `onnx-community` copy

ADR-0068 asks for one of two things: convert Google's file with a recorded tool
and version, or record why the `onnx-community` copy is used. This change uses the
copy, for these reasons.

* Google's original is a TFLite file. tract cannot read TFLite
  (`tract-tflite` is unimplemented), so a conversion to ONNX is needed.
* A conversion needs the `.tflite` download from Google and a Python tool chain
  (for example `tf2onnx`). The owner approved neither, and the repository has no
  such tool chain. The repository's rule is to download nothing that is not
  approved and to pin what it uses.
* The copy loads in tract 0.23.10, and its input and output match the
  ADR's description (see below). Its SHA-256 is pinned and a test in
  `segmenter.rs` checks the embedded bytes against it.

What this does not prove: the repository does not say which source file or which
converter made `model.onnx`. This change did not compare its output with Google's
TFLite file or with MediaPipe. The model is trusted by its pinned hash only.

## Input and output

Read by loading the file with tract, not guessed. The file names its batch size
`batch_size`. The worker sets it to 1, so every shape is fixed.

| | Name | Shape | Type |
| --- | --- | --- | --- |
| Input | `pixel_values` | `[batch_size, 3, 144, 256]` (NCHW, RGB planar) | float32, 0 to 1 |
| Output | `alphas` (graph node `/Sigmoid_2`) | `[batch_size, 1, 144, 256]` | float32, 0 to 1 |

Operators in the file: Add, Clip, Concat, Conv, ConvTranspose, HardSwish, Mul,
ReduceMean, Resize, Shape, Sigmoid and StridedSlice. tract 0.23.10 loads and
optimises all of them.

## Updating the model

1. Get the approval of the project owner for the new file.
2. Record the new URL with its commit revision, the date, the size and the
   SHA-256 here, and read the input and output again.
3. Put the new file here, set `MODEL_SHA256` in `segmenter.rs` and run the
   segmenter tests and the ignored measurement (`measure_mask_time`).
