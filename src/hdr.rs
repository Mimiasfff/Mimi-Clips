use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

pub const USUAL_WHITE: u32 = 203;
#[cfg_attr(unix, allow(dead_code))]
const TAG: &str = "MimiClip white ";
const KNEE: f32 = 0.8;

static BRIGHTNESS: AtomicU32 = AtomicU32::new(100);

pub fn set_brightness(percent: u32) {
    BRIGHTNESS.store(percent.clamp(25, 400), Ordering::Relaxed);
}

fn white(nits: u32) -> f32 {
    nits.clamp(40, 2000) as f32 * 100.0 / BRIGHTNESS.load(Ordering::Relaxed) as f32
}

#[cfg_attr(unix, allow(dead_code))]
pub fn tag(white: u32) -> String {
    format!("{TAG}{white}")
}

pub fn read_tag(comment: &str) -> u32 {
    comment.strip_prefix("MimiClip white ").and_then(|n| n.trim().parse().ok()).filter(|n| (40..=2000).contains(n)).unwrap_or(USUAL_WHITE)
}

fn available() -> bool {
    static FOUND: OnceLock<bool> = OnceLock::new();
    *FOUND.get_or_init(|| {
        let out =
            crate::process::command("ffmpeg").args(["-hide_banner", "-h", "filter=zscale"]).stdin(std::process::Stdio::null()).output();
        out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("npl"))
    })
}

pub fn to_normal(clip_white: Option<u32>) -> String {
    let Some(nits) = clip_white.filter(|_| available()) else { return String::new() };
    let npl = white(nits);
    format!(
        "zscale=t=linear:npl={npl:.1},format=gbrpf32le,zscale=p=bt709,tonemap=mobius:param={KNEE}:desat=0:peak={:.2},\
         zscale=t=iec61966-2-1:m=bt709:r=limited,setparams=color_trc=bt709,format=yuv420p,",
        (1000.0 / npl).max(1.5)
    )
}

pub fn to_hdr10() -> &'static str {
    "zscale=t=smpte2084:p=bt2020:m=bt2020nc:r=limited,"
}

#[cfg(windows)]
fn shader(body: &str) -> String {
    use std::fmt::Write;
    let text = format!(
        "//!HOOK MAIN\n//!BIND HOOKED\n//!DESC MimiClip\nvec4 hook() {{\nvec4 c = HOOKED_tex(HOOKED_pos);\n{body}\nreturn c;\n}}\n"
    );
    text.bytes().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

#[cfg(windows)]
pub const VULKAN: [&str; 4] = ["-init_hw_device", "vulkan=vk", "-filter_hw_device", "vk"];

#[cfg(windows)]
pub fn live_to_normal(screen_white: u32, format: &str) -> String {
    let (scale, rest) = (white(screen_white) / 80.0, 1.0 - KNEE);
    let code = shader(&format!(
        "vec3 v = max(c.rgb, vec3(0.0)) / {scale:.4};\nfloat m = max(v.r, max(v.g, v.b));\n\
         if (m > {KNEE:.4}) v *= ({KNEE:.4} + {rest:.4} * (1.0 - exp(-(m - {KNEE:.4}) / {rest:.4}))) / m;\nc.rgb = v;"
    ));
    let (space, range) = if format == "rgb24" { ("gbr", "full") } else { ("bt709", "limited") };
    format!(
        "setparams=color_trc=linear:color_primaries=bt709:colorspace=gbr:range=full,hwupload,\
         libplacebo=custom_shader_bin={code}:colorspace={space}:color_primaries=bt709:color_trc=iec61966-2-1:range={range}:format={}:\
         tonemapping=clip:peak_detect=0:dithering=none,hwdownload,format={},setparams=color_trc=bt709",
        if format == "rgb24" { "rgba" } else { format },
        if format == "rgb24" { "rgba" } else { format },
    )
}

#[cfg(windows)]
pub fn live_to_hdr10() -> String {
    let code = shader(
        "vec3 y = pow(clamp(c.rgb * 0.008, 0.0, 1.0), vec3(0.1593017578125));\n\
         c.rgb = pow((0.8359375 + 18.8515625 * y) / (1.0 + 18.6875 * y), vec3(78.84375));",
    );
    format!(
        "setparams=color_trc=smpte2084:color_primaries=bt709:colorspace=gbr:range=full,hwupload,\
         libplacebo=custom_shader_bin={code}:colorspace=bt2020nc:color_primaries=bt2020:color_trc=smpte2084:range=limited:format=p010le:\
         tonemapping=clip:peak_detect=0:dithering=none,hwdownload,format=p010le"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_brightness_note_is_read_back() {
        assert_eq!(read_tag(&tag(480)), 480);
        assert_eq!(read_tag("made with a phone"), USUAL_WHITE);
        assert_eq!(read_tag("MimiClip white 999999"), USUAL_WHITE);
        assert!(to_normal(None).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn live_hdr_matches_the_right_brightness() {
        use std::io::Write;
        use std::process::Stdio;
        const N: usize = 64;
        let half = |v: f32| {
            let bits = v.to_bits();
            let exp = (bits >> 23) as i32 - 127 + 15;
            ((exp << 10) as u32 | (bits >> 13 & 0x3FF)) as u16
        };
        let run = |light: f32, filter: &str, format: &str| -> Option<Vec<u8>> {
            let mut child = crate::process::command("ffmpeg")
                .args(["-v", "error"])
                .args(VULKAN)
                .args(["-f", "rawvideo", "-pix_fmt", "rgbaf16le", "-s", "64x64", "-i", "pipe:0", "-vf", filter])
                .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", format, "pipe:1"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            let pixel: Vec<u8> = [light, light, light, 1.0].iter().flat_map(|v| half(*v).to_le_bytes()).collect();
            child.stdin.take()?.write_all(&pixel.repeat(N * N)).ok()?;
            let out = child.wait_with_output().ok()?;
            (out.status.success() && !out.stdout.is_empty()).then_some(out.stdout)
        };
        let normal = live_to_normal(200, "nv12");
        let Some(first) = run(0.5, &normal, "nv12") else {
            eprintln!("skipped: no Vulkan here");
            return;
        };
        assert!((i32::from(first[0]) - 122).abs() <= 2, "{}", first[0]);
        for (light, want) in [(0.1, 64), (1.0, 162), (2.5, 228), (12.5, 235)] {
            let got = i32::from(run(light, &normal, "nv12").unwrap()[0]);
            assert!((got - want).abs() <= 2, "{light}: {got} instead of {want}");
        }
        let picture = run(1.0, &live_to_normal(200, "rgb24"), "rgb24").unwrap();
        assert!((i32::from(picture[0]) - 170).abs() <= 2, "{}", picture[0]);
        for (light, want) in [(0.1, 311), (1.0, 490), (2.5, 571), (12.5, 723)] {
            let out = run(light, &live_to_hdr10(), "p010le").unwrap();
            let got = i32::from(u16::from_le_bytes([out[0], out[1]]) >> 6);
            assert!((got - want).abs() <= 3, "{light}: {got} instead of {want}");
        }
    }
}
