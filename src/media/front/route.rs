use super::base as native;
use crate::media::{Codec, Direction, Error, Result, Route};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Choice {
    #[default]
    Auto,
    Gpu,
    Cpu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallback {
    H264Gpu,
    H264Cpu,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prefs {
    pub decode: Choice,
    pub encode: Choice,
    pub hevc_encode_fallback: Vec<Fallback>,
    pub pad_audio: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            decode: Choice::Auto,
            encode: Choice::Auto,
            hevc_encode_fallback: vec![Fallback::H264Gpu, Fallback::H264Cpu],
            pad_audio: true,
        }
    }
}

const CPU_PICKED: &str = "the settings pick the CPU";
const VP9_RADEONSI: &str = "VP9 reads faster on the CPU with radeonsi";

fn reaches_gpu(choice: &Choice) -> bool {
    !matches!(choice, Choice::Cpu)
}

#[derive(Debug, Clone, Default)]
pub struct Caps {
    pub gpu: Vec<(Codec, Direction)>,
    pub gpu_missing: Option<String>,
    pub cpu: Vec<(Codec, Direction)>,
    pub gpu_driver: Option<String>,
}

impl Caps {
    pub fn detect(prefs: &Prefs) -> Self {
        Caps::probing(reaches_gpu(&prefs.decode) || reaches_gpu(&prefs.encode))
    }

    pub fn for_decode(prefs: &Prefs) -> Self {
        Caps::probing(reaches_gpu(&prefs.decode))
    }

    pub fn for_audio(_: &Prefs) -> Self {
        Caps::probing(false)
    }

    fn probing(gpu: bool) -> Self {
        let (gpu, gpu_missing, gpu_driver) = if gpu {
            let (found, missing) = native::gpu();
            (found, missing, native::driver())
        } else {
            (Vec::new(), Some(CPU_PICKED.to_string()), None)
        };
        Caps {
            gpu,
            gpu_missing,
            cpu: native::cpu(),
            gpu_driver,
        }
    }

    fn reads_slower_on_the_gpu(&self, codec: Codec) -> Option<&'static str> {
        let radeonsi = self
            .gpu_driver
            .as_deref()
            .is_some_and(|d| d.contains("radeonsi"));
        (radeonsi && codec == Codec::Vp9).then_some(VP9_RADEONSI)
    }

    fn has(&self, route: Route, codec: Codec, dir: Direction) -> bool {
        match route {
            Route::Gpu => self.gpu.contains(&(codec, dir)),
            Route::Cpu => self.cpu.contains(&(codec, dir)),
        }
    }

    fn why_not(&self, route: Route, codec: Codec, dir: Direction) -> String {
        let what = match dir {
            Direction::Decode => "decoder",
            Direction::Encode => "encoder",
        };
        match route {
            Route::Gpu => match &self.gpu_missing {
                Some(why) => format!("no GPU {codec} {what}: {why}"),
                None => format!("no GPU {codec} {what} on this machine"),
            },
            Route::Cpu if codec == Codec::Hevc && dir == Direction::Encode => {
                "HEVC encodes on the GPU only".to_string()
            }
            Route::Cpu => format!("no CPU {codec} {what} in this build"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked {
    pub route: Route,
    pub codec: Codec,
    pub reasons: Vec<String>,
}

impl Picked {
    pub fn said(&self) -> String {
        let head = format!("{} {}", self.codec, self.route);
        if self.reasons.is_empty() {
            head
        } else {
            format!("{head} ({})", self.reasons.join("; "))
        }
    }
}

pub fn pick_decode(codec: Codec, prefs: &Prefs, caps: &Caps) -> Result<Picked> {
    let slower = match &prefs.decode {
        Choice::Auto => caps.reads_slower_on_the_gpu(codec),
        Choice::Gpu | Choice::Cpu => None,
    };
    let order: &[Route] = match (&prefs.decode, slower) {
        (Choice::Auto, Some(_)) => &[Route::Cpu, Route::Gpu],
        (Choice::Auto | Choice::Gpu, _) => &[Route::Gpu, Route::Cpu],
        (Choice::Cpu, _) => &[Route::Cpu],
    };
    let tries = order.iter().map(|&r| (r, codec)).collect();
    let mut picked = pick(codec, Direction::Decode, tries, caps)?;
    if let (Some(why), Route::Cpu) = (slower, picked.route) {
        picked.reasons.insert(0, why.to_string());
    }
    Ok(picked)
}

pub fn pick_encode(codec: Codec, prefs: &Prefs, caps: &Caps) -> Result<Picked> {
    let tries = match &prefs.encode {
        Choice::Auto | Choice::Gpu => native_order(codec, prefs, &[Route::Gpu, Route::Cpu]),
        Choice::Cpu => native_order(codec, prefs, &[Route::Cpu]),
    };
    pick(codec, Direction::Encode, tries, caps)
}

fn pick(codec: Codec, dir: Direction, tries: Vec<(Route, Codec)>, caps: &Caps) -> Result<Picked> {
    let mut reasons = Vec::new();
    for (route, c) in tries {
        if c == Codec::Av1 && dir == Direction::Encode {
            let why = format!("AV1 encode isn't offered on the {route}");
            if !reasons.contains(&why) {
                reasons.push(why);
            }
            continue;
        }
        if route == Route::Gpu && (c == Codec::Aac || (c == Codec::Vp9 && dir == Direction::Encode))
        {
            continue;
        }
        if caps.has(route, c, dir) {
            if c != codec {
                reasons.push(format!("encoding {c} on the {route} instead"));
            }
            return Ok(Picked {
                route,
                codec: c,
                reasons,
            });
        }
        let why = caps.why_not(route, c, dir);
        if !reasons.contains(&why) {
            reasons.push(why);
        }
    }
    let verb = match dir {
        Direction::Decode => "decode",
        Direction::Encode => "encode",
    };
    Err(Error::Unsupported(format!(
        "can't {verb} {codec}: {}",
        reasons.join("; ")
    )))
}

fn native_order(codec: Codec, prefs: &Prefs, routes: &[Route]) -> Vec<(Route, Codec)> {
    if codec != Codec::Hevc {
        return routes.iter().map(|&r| (r, codec)).collect();
    }
    let mut out = Vec::new();
    if routes.contains(&Route::Gpu) {
        out.push((Route::Gpu, Codec::Hevc));
    } else {
        out.push((Route::Cpu, Codec::Hevc));
    }
    for f in &prefs.hevc_encode_fallback {
        let r = match f {
            Fallback::H264Gpu => Route::Gpu,
            Fallback::H264Cpu => Route::Cpu,
        };
        if routes.contains(&r) {
            out.push((r, Codec::H264));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps(gpu: &[(Codec, Direction)], cpu: &[(Codec, Direction)]) -> Caps {
        Caps {
            gpu: gpu.to_vec(),
            gpu_missing: None,
            cpu: cpu.to_vec(),
            gpu_driver: None,
        }
    }

    fn on(driver: &str, gpu: &[(Codec, Direction)], cpu: &[(Codec, Direction)]) -> Caps {
        Caps {
            gpu_driver: Some(driver.to_string()),
            ..caps(gpu, cpu)
        }
    }

    const RADEONSI: &str = "Mesa Gallium driver 25.2.0 for AMD Radeon RX 7900 XTX (radeonsi, navi31, LLVM 20.1.8, DRM 3.64)";
    const IHD: &str = "Intel iHD driver for Intel(R) Gen Graphics - 25.2.0";

    fn every(codecs: &[Codec]) -> Vec<(Codec, Direction)> {
        codecs.iter().map(|&c| (c, Direction::Decode)).collect()
    }

    #[test]
    fn vp9_on_radeonsi_reads_on_the_cpu_when_auto_and_says_why() {
        let both = every(&[Codec::Vp9, Codec::H264]);
        let amd = on(RADEONSI, &both, &both);
        let p = pick_decode(Codec::Vp9, &Prefs::default(), &amd).unwrap();
        assert_eq!((p.route, p.codec), (Route::Cpu, Codec::Vp9));
        assert_eq!(p.reasons, ["VP9 reads faster on the CPU with radeonsi"]);
        assert_eq!(
            p.said(),
            "VP9 CPU (VP9 reads faster on the CPU with radeonsi)"
        );
    }

    #[test]
    fn vp9_on_radeonsi_named_gpu_still_reads_on_the_gpu() {
        let both = every(&[Codec::Vp9]);
        let gpu = Prefs {
            decode: Choice::Gpu,
            ..Prefs::default()
        };
        let p = pick_decode(Codec::Vp9, &gpu, &on(RADEONSI, &both, &both)).unwrap();
        assert_eq!((p.route, p.reasons.len()), (Route::Gpu, 0));

        let cpu = Prefs {
            decode: Choice::Cpu,
            ..Prefs::default()
        };
        let p = pick_decode(Codec::Vp9, &cpu, &on(RADEONSI, &both, &both)).unwrap();
        assert_eq!((p.route, p.reasons.len()), (Route::Cpu, 0));
    }

    #[test]
    fn vp9_on_radeonsi_without_a_cpu_decoder_falls_back_to_the_gpu() {
        let gpu = every(&[Codec::Vp9]);
        let p = pick_decode(Codec::Vp9, &Prefs::default(), &on(RADEONSI, &gpu, &[])).unwrap();
        assert_eq!(p.route, Route::Gpu);
        assert_eq!(p.reasons, ["no CPU VP9 decoder in this build"]);
    }

    #[test]
    fn vp9_on_another_driver_reads_on_the_gpu() {
        let both = every(&[Codec::Vp9]);
        for caps in [on(IHD, &both, &both), caps(&both, &both)] {
            let p = pick_decode(Codec::Vp9, &Prefs::default(), &caps).unwrap();
            assert_eq!((p.route, p.reasons.len()), (Route::Gpu, 0));
        }
    }

    #[test]
    fn other_codecs_on_radeonsi_read_on_the_gpu() {
        let all = every(&[Codec::H264, Codec::Hevc, Codec::Av1]);
        let amd = on(RADEONSI, &all, &all);
        for codec in [Codec::H264, Codec::Hevc, Codec::Av1] {
            let p = pick_decode(codec, &Prefs::default(), &amd).unwrap();
            assert_eq!((p.route, p.reasons.len()), (Route::Gpu, 0), "{codec}");
        }
    }

    const D: Direction = Direction::Decode;
    const E: Direction = Direction::Encode;

    #[test]
    fn auto_prefers_the_gpu_then_the_cpu_and_never_ffmpeg() {
        let both = caps(&[(Codec::H264, D)], &[(Codec::H264, D)]);
        let p = pick_decode(Codec::H264, &Prefs::default(), &both).unwrap();
        assert_eq!((p.route, p.reasons.len()), (Route::Gpu, 0));

        let cpu = caps(&[], &[(Codec::H264, D)]);
        let p = pick_decode(Codec::H264, &Prefs::default(), &cpu).unwrap();
        assert_eq!(p.route, Route::Cpu);
        assert_eq!(p.reasons, ["no GPU H.264 decoder on this machine"]);

        let none = caps(&[], &[]);
        let e = pick_decode(Codec::Hevc, &Prefs::default(), &none).unwrap_err();
        assert!(e.to_string().contains("no CPU HEVC decoder"), "{e}");
    }

    #[test]
    fn hevc_without_a_gpu_encoder_falls_back_to_h264_gpu_then_cpu_saying_why() {
        let gpu264 = caps(&[(Codec::H264, E)], &[(Codec::H264, E)]);
        let p = pick_encode(Codec::Hevc, &Prefs::default(), &gpu264).unwrap();
        assert_eq!((p.route, p.codec), (Route::Gpu, Codec::H264));
        assert_eq!(
            p.reasons,
            [
                "no GPU HEVC encoder on this machine",
                "encoding H.264 on the GPU instead"
            ]
        );

        let cpu264 = caps(&[], &[(Codec::H264, E)]);
        let p = pick_encode(Codec::Hevc, &Prefs::default(), &cpu264).unwrap();
        assert_eq!((p.route, p.codec), (Route::Cpu, Codec::H264));
        assert!(
            p.reasons
                .contains(&"no GPU H.264 encoder on this machine".into())
        );

        let only_cpu = Prefs {
            encode: Choice::Cpu,
            ..Prefs::default()
        };
        let p = pick_encode(Codec::Hevc, &only_cpu, &cpu264).unwrap();
        assert_eq!((p.route, p.codec), (Route::Cpu, Codec::H264));
        assert_eq!(p.reasons[0], "HEVC encodes on the GPU only");

        let no_fallback = Prefs {
            hevc_encode_fallback: vec![],
            ..Prefs::default()
        };
        assert!(pick_encode(Codec::Hevc, &no_fallback, &cpu264).is_err());
    }

    #[test]
    fn the_default_prefs_refuse_in_one_line_with_no_ffmpeg_hint() {
        let prefs = Prefs::default();
        assert_eq!(
            (&prefs.decode, &prefs.encode),
            (&Choice::Auto, &Choice::Auto)
        );
        let all = [Codec::H264, Codec::Hevc, Codec::Vp9, Codec::Av1, Codec::Aac];
        let both: Vec<(Codec, Direction)> = all.iter().flat_map(|&c| [(c, D), (c, E)]).collect();
        let rich = caps(&both, &both);
        let bare = caps(&[], &[]);
        for codec in all {
            for refused in [
                pick_decode(codec, &prefs, &bare),
                pick_encode(codec, &prefs, &bare),
            ] {
                let e = refused.unwrap_err().to_string();
                assert!(!e.to_lowercase().contains("ffmpeg"), "{e}");
                assert_eq!(e.lines().count(), 1, "{e}");
                assert!(e.contains(&codec.to_string()), "{e}");
            }
        }
        let p = pick_decode(Codec::H264, &prefs, &rich).unwrap();
        assert_eq!((p.route, p.reasons.len()), (Route::Gpu, 0));
    }
}
