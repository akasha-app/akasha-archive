# Inference dependencies

The CPU inference build links ONNX Runtime 1.31.0 statically.
The native archives are pinned by SHA-256 in `scripts/runtime.json`
using the distribution manifest of ort-sys 2.0.0-rc.15. The Apple
archive also contains CoreML support. Archive selects the CPU provider.

- [ONNX Runtime source](https://github.com/microsoft/onnxruntime/tree/v1.31.0)
  and [dependency versions](https://github.com/microsoft/onnxruntime/blob/v1.31.0/cmake/deps.txt).
  The distribution includes the upstream LICENSE and ThirdPartyNotices.txt.
- [Eigen source at the revision pinned by ONNX Runtime](https://github.com/eigen-mirror/eigen/archive/1d8b82b0740839c0de7f1242a3585e3390ff5f33.zip).
  Eigen is available under the Mozilla Public License 2.0, reproduced
  in ThirdPartyNotices.txt. Archive carries no local Eigen patches.
- Rust bindings [ort](https://crates.io/crates/ort/2.0.0-rc.15) and
  [ort-sys](https://crates.io/crates/ort-sys/2.0.0-rc.15) use the MIT
  option reproduced in ort-MIT.txt.

Model weights, tokenizers and dictionaries are separate assets.
