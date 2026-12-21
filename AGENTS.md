# MimiClip Windows development

- Keep the Windows port on its own branch based on test-branch. Preserve the tutorial and keep main separate.
- Target all GeForce desktop and laptop models from the 10 series onward, alongside AMD and Intel GPUs. Maintain a path for older drivers, multi-GPU systems and devices without hardware encoding. Probe codecs on the machine instead of assuming support from product names.
- Optimize replay CPU, video-engine, 3D and memory use while retaining the selected resolution, frame rate, bitrate, replay length and audio tracks. Keep export quality independent of recording presets.
- Check a representative device from each family when available. Record which tests ran on real hardware and which used simulated capabilities. Avoid claiming universal hardware validation based on a single machine.
- Keep the distribution instructions and Windows GPU test checklist in WINDOWS.md current.
