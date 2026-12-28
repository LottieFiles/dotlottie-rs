#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Num {
    I32,
    F32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Param {
    I32,
    F32,
    Bytes,
    Words,
    Pairs,
    ToTwo,
    ToThree,
    ToFour,
    ToFive,
    ToNine,
}

impl Param {
    pub(crate) const fn flat(self) -> &'static [Num] {
        match self {
            Self::I32
            | Self::ToTwo
            | Self::ToThree
            | Self::ToFour
            | Self::ToFive
            | Self::ToNine => &[Num::I32],
            Self::F32 => &[Num::F32],
            Self::Bytes | Self::Words | Self::Pairs => &[Num::I32, Num::I32],
        }
    }

    pub(crate) const fn answers(self) -> usize {
        match self {
            Self::ToTwo => 2,
            Self::ToThree => 3,
            Self::ToFour => 4,
            Self::ToFive => 5,
            Self::ToNine => 9,
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum How {
    Tape,
    New,
    Ask,
    Peek,
    Get,
    Changed,
    Set,
    Copy,
    Take,
    Root,
    Same,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Function {
    pub(crate) interface: &'static str,
    pub(crate) name: &'static str,
    pub(crate) how: How,
    pub(crate) params: &'static [Param],
    pub(crate) result: Option<Num>,
}

impl Function {
    pub(crate) const fn record_len(&self) -> usize {
        let id = matches!(self.how, How::New) as usize;
        4 * (1 + self.params.len() + id)
    }
}

pub(crate) const FAR: u32 = 1 << 31;

pub(crate) const STOP: u32 = FAR | 1 << 30;
pub(crate) const OTHER_INPUT: u32 = 0;
pub(crate) const MISSING: u32 = 1;

const PACKAGE: &str = "dotlottie:script/";
const MAJOR: &str = "0";

pub(crate) const ROOT: u32 = 1;

macro_rules! contract {
    ($($interface:literal {
        $($(#[$gate:meta])* $call:ident $how:ident $name:literal ($($param:ident),*) $(-> $result:ident)?;)*
    })*) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        #[repr(u32)]
        pub(crate) enum Call { $($($(#[$gate])* $call,)*)* }

        impl Call {
            #[inline(always)]
            pub(crate) const fn of(index: u32) -> Option<Self> {
                const ALL: &[Call] = &[$($($(#[$gate])* Call::$call,)*)*];
                const {
                    let mut nth = 0;
                    while nth < ALL.len() {
                        assert!(ALL[nth] as usize == nth);
                        nth += 1;
                    }
                }

                if index < ALL.len() as u32 {
                    Some(unsafe { std::mem::transmute::<u32, Self>(index) })
                } else {
                    None
                }
            }
        }

        pub(crate) const FUNCTIONS: &[Function] = &[$($($(#[$gate])* Function {
            interface: $interface,
            name: $name,
            how: How::$how,
            params: &[$(Param::$param,)*],
            result: contract!(@result $($result)?),
        },)*)*];
    };
    (@result) => { None };
    (@result $result:ident) => { Some(Num::$result) };
}

contract! {
    "scene" {
        NodeNew New "[constructor]node"(I32) -> I32;
        NodeDrop Tape "[resource-drop]node"(I32);
        NodeId Same "[method]node.id"(I32) -> I32;
        NodeAdd Tape "[method]node.add"(I32, I32);
        NodeDetach Tape "[method]node.detach"(I32);
        NodeSetPosition Tape "[method]node.set-position"(I32, F32, F32);
        NodeSetTransform Tape "[method]node.set-transform"(I32, F32, F32, F32, F32, F32, F32);
        Root Root "root"() -> I32;
        NodeSetRotation Tape "[method]node.set-rotation"(I32, F32);
        NodeSetScale Tape "[method]node.set-scale"(I32, F32, F32);
        NodeSetPivot Tape "[method]node.set-pivot"(I32, F32, F32);
        NodeSetOpacity Tape "[method]node.set-opacity"(I32, F32);
        NodeSetVisible Tape "[method]node.set-visible"(I32, I32);
        NodeSetBlend Tape "[method]node.set-blend"(I32, I32);
        NodeInsertBefore Tape "[method]node.insert-before"(I32, I32, I32);
        NodeSetClip Tape "[method]node.set-clip"(I32, I32, I32);
        NodeSetMask Tape "[method]node.set-mask"(I32, I32, I32, I32);
        NodeDuplicate New "[method]node.duplicate"(I32) -> I32;
        NodeBounds Ask "[method]node.bounds"(I32, ToFive);
        NodeContains Ask "[method]node.contains"(I32, F32, F32) -> I32;
        Pick Ask "pick"(F32, F32, ToTwo);
    }
    "shape" {
        ShapeClear Tape "clear"(I32);
        ShapeRect Tape "rect"(I32, F32, F32, F32, F32, F32);
        ShapeSetPath Tape "set-path"(I32, Bytes, Words);
        ShapeFill Tape "fill"(I32, I32);
        ShapeMoveTo Tape "move-to"(I32, F32, F32);
        ShapeLineTo Tape "line-to"(I32, F32, F32);
        ShapeCubicTo Tape "cubic-to"(I32, F32, F32, F32, F32, F32, F32);
        ShapeClose Tape "close"(I32);
        ShapeEllipse Tape "ellipse"(I32, F32, F32, F32, F32);
        ShapeFillGradient Tape "fill-gradient"(I32, I32);
        ShapeSetFillRule Tape "set-fill-rule"(I32, I32);
        ShapeStroke Tape "stroke"(I32, F32, I32);
        ShapeStrokeGradient Tape "stroke-gradient"(I32, F32, I32);
        ShapeSetStrokeStyle Tape "set-stroke-style"(I32, I32, I32, F32);
        ShapeSetStrokeFirst Tape "set-stroke-first"(I32, I32);
        ShapeSetDash Tape "set-dash"(I32, Words, F32);
        ShapeSetTrim Tape "set-trim"(I32, F32, F32, I32);
    }
    "paint" {
        GradientLinear New "[static]gradient.linear"(F32, F32, F32, F32) -> I32;
        GradientRadial New "[static]gradient.radial"(F32, F32, F32, F32, F32, F32) -> I32;
        GradientDrop Tape "[resource-drop]gradient"(I32);
        GradientSetStops Tape "[method]gradient.set-stops"(I32, Pairs);
    }
    "text" {
        TextSetText Tape "set-text"(I32, Bytes);
        TextSetFont Tape "set-font"(I32, Bytes, F32);
        TextFill Tape "fill"(I32, I32);
        TextSetOutline Tape "set-outline"(I32, F32, I32);
        TextSetSpacing Tape "set-spacing"(I32, F32, F32);
        TextSetAlign Tape "set-align"(I32, F32, F32);
        TextSetBox Tape "set-box"(I32, F32, F32, I32);
        TextLineCount Ask "line-count"(I32) -> I32;
        TextMeasure Ask "measure"(I32, ToTwo);
    }
    "picture" {
        PictureLoad Ask "load"(I32, Bytes) -> I32;
        PictureSetPixels Tape "set-pixels"(I32, I32, I32, Bytes);
        PictureSetSize Tape "set-size"(I32, F32, F32);
        PictureNaturalSize Ask "natural-size"(I32, ToThree);
    }
    "animation" {
        AnimationLoad Ask "load"(I32, Bytes, ToFive);
        AnimationPlay Tape "play"(I32);
        AnimationPause Tape "pause"(I32);
        AnimationFrame Ask "frame"(I32) -> F32;
        AnimationSetFrame Tape "set-frame"(I32, F32);
        AnimationSetSpeed Tape "set-speed"(I32, F32);
        AnimationSetLooping Tape "set-looping"(I32, I32);
        AnimationSetSegment Tape "set-segment"(I32, F32, F32);
        AnimationIsComplete Ask "is-complete"(I32) -> I32;
        AnimationMarker Ask "marker"(I32, Bytes, ToThree);
    }
    "slots" {
        SlotsFind Ask "find"(I32, Bytes, I32, ToTwo);
        SlotsSetColor Tape "set-color"(I32, I32, I32);
        SlotsSetText Tape "set-text"(I32, I32, Bytes);
        SlotsSetImage Ask "set-image"(I32, I32, Bytes) -> I32;
        SlotsSetNumber Tape "set-number"(I32, I32, F32);
        SlotsSetPoint Tape "set-point"(I32, I32, F32, F32);
        SlotsReset Tape "reset"(I32, I32);
    }
    "device" {
        DeviceEventAt Peek "event-at"(I32, ToNine);
        DeviceViewport Peek "viewport"(ToFour);
        DeviceCanvasSize Peek "canvas-size"(ToTwo);
    }
    "inputs" {
        InputsFind Ask "find"(Bytes, I32, ToTwo);
        InputsChanged Changed "changed"(I32) -> I32;
        InputsNumber Get "number"(I32) -> F32;
        InputsBoolean Get "boolean"(I32) -> I32;
        InputsColor Get "color"(I32) -> I32;
        InputsChoice Get "choice"(I32) -> I32;
        InputsText Copy "text"(I32, ToTwo);
        InputsNumbers Copy "numbers"(I32, ToTwo);
        InputsFired Get "fired"(I32) -> I32;
        InputsSetNumber Set "set-number"(I32, F32);
        InputsSetBoolean Set "set-boolean"(I32, I32);
        InputsSetColor Set "set-color"(I32, I32);
        InputsSetChoice Set "set-choice"(I32, I32);
        InputsSetText Set "set-text"(I32, Bytes);
        InputsSetNumbers Set "set-numbers"(I32, Words);
        InputsFire Tape "fire"(I32);
    }
    "audio" {
        SoundLoad Ask "[static]sound.load"(Bytes, ToTwo);
        SoundFromSamples Ask "[static]sound.from-samples"(I32, I32, Words) -> I32;
        SoundSeconds Ask "[method]sound.seconds"(I32) -> F32;
        SoundPlay New "[method]sound.play"(I32, F32) -> I32;
        SoundDrop Tape "[resource-drop]sound"(I32);
        PlaybackSetLooping Tape "[method]playback.set-looping"(I32, I32);
        PlaybackSetVolume Tape "[method]playback.set-volume"(I32, F32, F32);
        PlaybackSetSpeed Tape "[method]playback.set-speed"(I32, F32, F32);
        PlaybackPause Tape "[method]playback.pause"(I32);
        PlaybackResume Tape "[method]playback.resume"(I32);
        PlaybackStop Tape "[method]playback.stop"(I32, F32);
        PlaybackPosition Ask "[method]playback.position"(I32, ToTwo);
        PlaybackDrop Tape "[resource-drop]playback"(I32);
    }
    "jobs" {
        JobsRun Ask "run"(I32);
    }
    "workers" {
        WorkerNew New "[constructor]worker"() -> I32;
        WorkerPost Tape "[method]worker.post"(I32, Bytes);
        WorkerPoll Take "[method]worker.poll"(I32, ToThree);
        WorkerDrop Tape "[resource-drop]worker"(I32);
        WorkersAnswer Ask "answer"(Bytes);
    }
    "gpu" {
        ShaderLoad Ask "[static]shader.load"(Bytes, ToTwo);
        ShaderDrop Tape "[resource-drop]shader"(I32);
        MaterialNew New "[constructor]material"(I32) -> I32;
        MaterialSetValues Tape "[method]material.set-values"(I32, Words);
        MaterialSetSurface Tape "[method]material.set-surface"(I32, I32, I32);
        MaterialSetBlend Tape "[method]material.set-blend"(I32, I32);
        MaterialSetDepth Tape "[method]material.set-depth"(I32, I32);
        MaterialDrop Tape "[resource-drop]material"(I32);
        MeshNew Ask "[constructor]mesh"(Bytes, Words, Words) -> I32;
        MeshDrop Tape "[resource-drop]mesh"(I32);
        SurfaceNew New "[constructor]surface"(I32, I32, I32) -> I32;
        SurfaceShow Tape "[method]surface.show"(I32, I32);
        SurfaceClear Tape "[method]surface.clear"(I32, I32);
        SurfaceSetPixels Tape "[method]surface.set-pixels"(I32, Bytes);
        SurfaceFill Tape "[method]surface.fill"(I32, I32);
        SurfaceDrawNode Tape "[method]surface.draw-node"(I32, I32);
        SurfaceDraw Tape "[method]surface.draw"(I32, I32, I32, I32);
        SurfaceDrop Tape "[resource-drop]surface"(I32);
    }
    "system" {
        SystemLog Ask "log"(Bytes);
        SystemNow Ask "now"(ToThree);
        SystemSeed Ask "seed"() -> I32;
        SystemHas Ask "has"(Bytes) -> I32;
    }
}

pub(crate) const CASES: &[(&str, &str, &[&str])] = &[
    (
        "scene",
        "kind",
        &["group", "shape", "text", "picture", "animation"],
    ),
    (
        "scene",
        "blend",
        &[
            "normal",
            "multiply",
            "screen",
            "overlay",
            "darken",
            "lighten",
            "color-dodge",
            "color-burn",
            "hard-light",
            "soft-light",
            "difference",
            "exclusion",
            "hue",
            "saturation",
            "color",
            "luminosity",
            "add",
        ],
    ),
    (
        "scene",
        "mask",
        &[
            "alpha",
            "inverse-alpha",
            "luma",
            "inverse-luma",
            "add",
            "subtract",
            "intersect",
            "difference",
            "lighten",
            "darken",
        ],
    ),
    ("shape", "cap", &["butt", "round", "square"]),
    ("shape", "join", &["miter", "round", "bevel"]),
    ("shape", "fill-rule", &["non-zero", "even-odd"]),
    (
        "text",
        "wrap",
        &["none", "character", "word", "smart", "ellipsis"],
    ),
    ("gpu", "format", &["color", "half"]),
    ("gpu", "blend", &["replace", "normal", "add"]),
    (
        "slots",
        "kind",
        &["color", "text", "image", "number", "point"],
    ),
    (
        "inputs",
        "kind",
        &[
            "number", "boolean", "color", "choice", "text", "trigger", "numbers",
        ],
    ),
];

pub(crate) fn has(name: &[u8]) -> bool {
    let Some((interface, own)) = std::str::from_utf8(name)
        .ok()
        .and_then(|name| name.split_once('.'))
    else {
        return false;
    };
    let is_called = |name: &str| name.rsplit(']').next() == Some(own);
    let mut functions = FUNCTIONS.iter();
    let mut enums = CASES.iter();

    functions.any(|of| of.interface == interface && is_called(of.name))
        || own.split_once('.').is_some_and(|(ty, case)| {
            enums.any(|(of, name, cases)| (*of, *name) == (interface, ty) && cases.contains(&case))
        })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Named {
    Function(usize),
    Missing,
    OtherVersion,
    Foreign,
}

pub(crate) fn find(module: &str, name: &str) -> Named {
    let Some(interface) = module.strip_prefix(PACKAGE) else {
        return Named::Foreign;
    };
    let Some(interface) = unversioned(interface) else {
        return Named::OtherVersion;
    };
    FUNCTIONS
        .iter()
        .position(|function| function.interface == interface && function.name == name)
        .map_or(Named::Missing, Named::Function)
}

fn unversioned(versioned: &str) -> Option<&str> {
    let (name, version) = versioned.split_once('@')?;

    (version.split('.').next() == Some(MAJOR)).then_some(name)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Hook {
    Init,
    Update,
    Job,
    Message,
}

impl Hook {
    pub(crate) fn is_of_another_version(name: &str) -> bool {
        let interface = name
            .strip_prefix(PACKAGE)
            .and_then(|of| of.split('#').next());

        interface.is_some_and(|interface| unversioned(interface).is_none())
    }

    pub(crate) fn of(name: &str) -> Option<Self> {
        let (interface, function) = name.strip_prefix(PACKAGE)?.split_once('#')?;

        match (unversioned(interface)?, function) {
            ("lifecycle", "init") => Some(Self::Init),
            ("lifecycle", "update") => Some(Self::Update),
            ("work", "job") => Some(Self::Job),
            ("inbox", "message") => Some(Self::Message),
            _ => None,
        }
    }

    pub(crate) const fn params(self) -> &'static [Num] {
        match self {
            Self::Init => &[Num::F32, Num::F32],
            Self::Update => &[Num::F32],
            Self::Job => &[Num::I32],
            Self::Message => &[Num::I32, Num::I32],
        }
    }
}
