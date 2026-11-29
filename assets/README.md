# Test assets

`test_cube.gltf` is a tiny self-contained glTF 2.0 cube (embedded base64 buffer)
used by `engine/src/gltf_import.rs` tests and by the editor smoke mode:

```powershell
cargo run -p nex-editor -- --smoke 60 --asset assets/test_cube.gltf
```
