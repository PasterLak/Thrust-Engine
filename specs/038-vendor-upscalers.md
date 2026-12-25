# 038 Vendor upscalers

## Goal
FSR and XeSS as a choice at run time beside DLSS and the built-in upscaler, mainly for cards that are not from NVIDIA.

## Design
- Files lie in `fsr/` and `xess/` beside the program, else in `third_party/sdk/`. `bash tools/setup-upscalers.sh` downloads the signed files from AMD and Intel and checks them. FSR needs `amd_fidelityfx_loader_vk.dll` and `amd_fidelityfx_upscaler_vk.dll`, XeSS needs `libxess.dll`. The licence texts go with them into a shipped program.
- XeSS names the instance and device extensions it needs, so its library must be there when `Gpu` is made. FSR gets every optional feature its models may use and the device has.
- Both read the same images as DLSS: linear HDR colour before tone mapping, reversed depth without a far plane (near plane 0.05 m), motion from the current to the previous frame as a share of the picture, scaled to render pixels. The jitter they expect moves the picture, the one of the engine moves the sample, so its sign is turned. Exposure is measured by the library.
- The engine's own denoiser runs before them, and `ray_reconstruction` has no effect. Their own sharpening stays off, `Settings::sharpness` follows as with every upscaler.
- Render sizes come from the library. FSR divides each side by 1, 1.5, 1.7 and 2, XeSS by 1, 1.7, 2 and 2.3 for native, quality, balanced and performance.
- `upscaling` example, 1920x1080 on an RTX 3060 Ti, SDK 2.4 and 3.0.2 (which report FSR 3.1.6 and XeSS 2.0.2). GPU time of the pass at quality and performance: FSR 0.73 and 0.63 ms, XeSS 1.39 and 1.34 ms, DLSS 1.17 and 2.14 ms. Video memory: FSR 84 and 70 MB, XeSS 80 MB. FSR 4 runs only on AMD cards and is untested.
- The shaders inside the FSR library declare 32-bit formats for images it creates with 16 bits. The validation layer reports it, the engine cannot change it, and nothing hides it. XeSS and the engine itself report nothing.
- An error leaves the built-in upscaler running and is returned by `Renderer::apply`. They are for a monitor only, like DLSS.
- A shift of the origin does not reset them. They keep only pictures, and the engine moves the camera of the last frame before it writes the motion.

## Acceptance
- The `upscaling` example draws one still and one moving scene with every mode and compares it with a picture of four times the samples. FSR and XeSS at quality stay within 0.3 of 255 of DLSS.
- Without the libraries every request returns an error and the built-in upscaler draws.
- Validation reports nothing but the known formats inside the FSR library.
