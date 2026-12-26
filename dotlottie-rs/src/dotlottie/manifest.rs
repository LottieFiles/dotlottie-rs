use crate::json::{
    array_of, array_of_supported, opt, write_f32, write_seq, write_str, ObjWriter, Value,
};

#[derive(Debug, Clone)]
pub struct ManifestInitial {
    pub animation: Option<String>,
    pub state_machine: Option<String>,
    /// The script that starts with the file. Without an [`Self::animation`] it is all
    /// that does.
    pub script: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ManifestTheme {
    pub id: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ManifestStateMachine {
    pub id: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ManifestScript {
    pub id: String,
    pub name: Option<String>,
    /// The width and height of its stage. Without them it is as large as the animation.
    pub size: Option<[f32; 2]>,
    /// What an app can set and read while it runs, in the order to show them.
    pub inputs: Vec<ManifestInput>,
}

/// An input of a script. All but the id and the value is for an app that shows it to
/// people, and nobody is held to it.
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestInput {
    pub id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    /// Inputs of one group belong together.
    pub group: Option<String>,
    /// Only the script sets it: show what it is, and no control.
    pub readonly: bool,
    /// What it is of, and what it starts as.
    pub value: ManifestInputValue,
    /// Of a number.
    pub min: Option<f32>,
    pub max: Option<f32>,
    pub step: Option<f32>,
    pub unit: Option<String>,
    /// Of a text, in characters.
    pub max_length: Option<u32>,
    /// Of a choice, at least one.
    pub options: Vec<ManifestInputOption>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ManifestInputValue {
    Number(f32),
    Boolean(bool),
    /// `0xRRGGBBAA`.
    Color(u32),
    /// The [`ManifestInputOption::value`] of one of the options.
    Choice(u32),
    Text(String),
    Trigger,
    Numbers(Vec<f32>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ManifestInputOption {
    pub value: u32,
    pub name: Option<String>,
}

/// The most inputs a script has. The others are left out.
const MAX_INPUTS: usize = 256;

#[derive(Debug, Clone)]
pub struct ManifestAnimation {
    pub id: String,
    pub name: Option<String>,
    pub themes: Option<Vec<String>>,
    pub background: Option<String>,
    pub initial_theme: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Manifest {
    pub version: Option<String>,
    pub generator: Option<String>,

    pub initial: Option<ManifestInitial>,

    pub animations: Vec<ManifestAnimation>,
    pub themes: Option<Vec<ManifestTheme>>,
    pub state_machines: Option<Vec<ManifestStateMachine>>,
    pub scripts: Option<Vec<ManifestScript>>,
}

fn id_name<T>(v: &Value, make: impl Fn(String, Option<String>) -> T) -> Option<T> {
    Some(make(
        v.str_field("id")?.to_owned(),
        v.opt_str_field("name")?,
    ))
}

fn script(v: &Value) -> Option<ManifestScript> {
    let side = |key| {
        v.f32_field(key)
            .filter(|side| *side > 0.0 && side.is_finite())
    };

    Some(ManifestScript {
        id: v.str_field("id")?.to_owned(),
        name: v.str_field("name").map(str::to_owned),
        size: side("width").zip(side("height")).map(<[f32; 2]>::from),
        inputs: v.get("inputs").map(inputs).unwrap_or_default(),
    })
}

/// Those that are right, and the first of each id.
fn inputs(v: &Value) -> Vec<ManifestInput> {
    let mut inputs: Vec<ManifestInput> = Vec::new();
    for input in v.as_array().into_iter().flatten().filter_map(input) {
        if inputs.len() < MAX_INPUTS && inputs.iter().all(|other| other.id != input.id) {
            inputs.push(input);
        }
    }

    inputs
}

fn input(v: &Value) -> Option<ManifestInput> {
    let text = |key| v.str_field(key).map(str::to_owned);
    let number = |key| v.f32_field(key).filter(|number| number.is_finite());
    let options = v
        .get("options")
        .and_then(|options| array_of_supported(options, input_option))
        .unwrap_or_default();
    let ty = v.str_field("type")?;

    Some(ManifestInput {
        // The C API has no way to say one with a NUL.
        id: text("id").filter(|id| !id.contains('\0'))?,
        name: text("name"),
        description: text("description"),
        group: text("group"),
        readonly: v.get("readonly").and_then(Value::as_bool).unwrap_or(false),
        value: input_value(ty, v.get("value"), &options)?,
        min: number("min"),
        max: number("max"),
        step: number("step"),
        unit: text("unit"),
        max_length: v.u32_field("maxLength"),
        options: if ty == "choice" { options } else { Vec::new() },
    })
}

fn input_option(v: &Value) -> Option<ManifestInputOption> {
    Some(ManifestInputOption {
        value: v.u32_field("value")?,
        name: v.str_field("name").map(str::to_owned),
    })
}

/// What an input of that type starts as, which it need not say. `None` if it is wrong.
fn input_value(
    ty: &str,
    value: Option<&Value>,
    options: &[ManifestInputOption],
) -> Option<ManifestInputValue> {
    let finite = |v: &Value| v.as_f32().filter(|number| number.is_finite());

    Some(match ty {
        "number" => ManifestInputValue::Number(opt(value, finite)?.unwrap_or(0.0)),
        "boolean" => ManifestInputValue::Boolean(opt(value, Value::as_bool)?.unwrap_or(false)),
        "color" => {
            let color = opt(value, |v| color(v.as_str()?))?;
            ManifestInputValue::Color(color.unwrap_or(0xFF))
        }
        "choice" => {
            let first = options.first()?.value;
            let is_there = |value: &u32| options.iter().any(|option| option.value == *value);
            let value = opt(value, |v| v.as_u32().filter(is_there))?;
            ManifestInputValue::Choice(value.unwrap_or(first))
        }
        "text" => {
            let text = opt(value, |v| v.as_str().map(str::to_owned))?;
            ManifestInputValue::Text(text.unwrap_or_default())
        }
        "numbers" => {
            let numbers = opt(value, |v| array_of(v, finite))?;
            ManifestInputValue::Numbers(numbers.unwrap_or_default())
        }
        "trigger" => ManifestInputValue::Trigger,
        _ => return None,
    })
}

/// `#RRGGBB` or `#RRGGBBAA`.
pub(crate) fn color(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#')?;
    if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let number = u32::from_str_radix(digits, 16).ok()?;

    match digits.len() {
        6 => Some(number << 8 | 0xFF),
        8 => Some(number),
        _ => None,
    }
}

fn write_input(input: &ManifestInput, out: &mut String) {
    use std::fmt::Write;

    let mut o = ObjWriter::new(out);
    write_str(&input.id, o.field("id"));
    write_opt_str(o.field("name"), &input.name);
    let mut text = |key, text: &Option<String>| {
        if let Some(text) = text {
            write_str(text, o.field(key));
        }
    };
    text("description", &input.description);
    text("group", &input.group);
    let ty = match input.value {
        ManifestInputValue::Number(_) => "number",
        ManifestInputValue::Boolean(_) => "boolean",
        ManifestInputValue::Color(_) => "color",
        ManifestInputValue::Choice(_) => "choice",
        ManifestInputValue::Text(_) => "text",
        ManifestInputValue::Trigger => "trigger",
        ManifestInputValue::Numbers(_) => "numbers",
    };
    write_str(ty, o.field("type"));
    if input.readonly {
        o.field("readonly").push_str("true");
    }
    // Writing to a `String` does not fail.
    let _ = match &input.value {
        ManifestInputValue::Number(number) => {
            write_f32(*number, o.field("value"));
            Ok(())
        }
        ManifestInputValue::Boolean(is) => write!(o.field("value"), "{is}"),
        ManifestInputValue::Color(color) => write!(o.field("value"), "\"#{color:08X}\""),
        ManifestInputValue::Choice(choice) => write!(o.field("value"), "{choice}"),
        ManifestInputValue::Text(text) => {
            write_str(text, o.field("value"));
            Ok(())
        }
        ManifestInputValue::Numbers(numbers) => {
            write_seq(o.field("value"), numbers, |number, out| {
                write_f32(*number, out);
            });
            Ok(())
        }
        ManifestInputValue::Trigger => Ok(()),
    };
    for (key, number) in [("min", input.min), ("max", input.max), ("step", input.step)] {
        if let Some(number) = number {
            write_f32(number, o.field(key));
        }
    }
    if let Some(unit) = &input.unit {
        write_str(unit, o.field("unit"));
    }
    if let Some(most) = input.max_length {
        let _ = write!(o.field("maxLength"), "{most}");
    }
    if !input.options.is_empty() {
        write_seq(o.field("options"), &input.options, |option, out| {
            let mut oo = ObjWriter::new(out);
            let _ = write!(oo.field("value"), "{}", option.value);
            write_opt_str(oo.field("name"), &option.name);
            oo.finish();
        });
    }
    o.finish();
}

fn write_opt_str(out: &mut String, s: &Option<String>) {
    match s {
        Some(s) => write_str(s, out),
        None => out.push_str("null"),
    }
}

impl Manifest {
    pub fn from_json(s: &str) -> Option<Manifest> {
        let root = Value::parse(s).ok()?;
        Self::from_value(&root)
    }

    fn from_value(root: &Value) -> Option<Manifest> {
        let initial = opt(root.get("initial"), |v| {
            if !v.is_object() {
                return None;
            }
            Some(ManifestInitial {
                animation: v.opt_str_field("animation")?,
                state_machine: v.opt_str_field("stateMachine")?,
                // What is wrong with a script does not keep the rest from loading.
                script: v.str_field("script").map(str::to_owned),
            })
        })?;

        let animations = array_of(root.get("animations")?, |a| {
            Some(ManifestAnimation {
                id: a.str_field("id")?.to_owned(),
                name: a.opt_str_field("name")?,
                themes: opt(a.get("themes"), |t| {
                    array_of(t, |s| s.as_str().map(str::to_owned))
                })?,
                background: a.opt_str_field("background")?,
                initial_theme: a.opt_str_field("initialTheme")?,
            })
        })?;

        Some(Manifest {
            // Some write it as a number.
            version: opt(root.get("version"), |v| {
                let number = || v.as_f64().map(|number| number.to_string());
                v.as_str().map(str::to_owned).or_else(number)
            })?,
            generator: root.opt_str_field("generator")?,
            initial,
            animations,
            themes: opt(root.get("themes"), |t| {
                array_of(t, |v| id_name(v, |id, name| ManifestTheme { id, name }))
            })?,
            state_machines: opt(root.get("stateMachines"), |s| {
                array_of(s, |v| {
                    id_name(v, |id, name| ManifestStateMachine { id, name })
                })
            })?,
            scripts: root
                .get("scripts")
                .and_then(|scripts| array_of_supported(scripts, script)),
        })
    }

    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(256);
        let mut o = ObjWriter::new(&mut out);
        write_opt_str(o.field("version"), &self.version);
        write_opt_str(o.field("generator"), &self.generator);
        {
            let out = o.field("initial");
            match &self.initial {
                None => out.push_str("null"),
                Some(i) => {
                    let mut io = ObjWriter::new(out);
                    write_opt_str(io.field("animation"), &i.animation);
                    write_opt_str(io.field("stateMachine"), &i.state_machine);
                    if let Some(script) = &i.script {
                        write_str(script, io.field("script"));
                    }
                    io.finish();
                }
            }
        }
        write_seq(o.field("animations"), &self.animations, |a, out| {
            let mut ao = ObjWriter::new(out);
            write_str(&a.id, ao.field("id"));
            write_opt_str(ao.field("name"), &a.name);
            {
                let out = ao.field("themes");
                match &a.themes {
                    None => out.push_str("null"),
                    Some(themes) => write_seq(out, themes, |t, out| write_str(t, out)),
                }
            }
            write_opt_str(ao.field("background"), &a.background);
            write_opt_str(ao.field("initialTheme"), &a.initial_theme);
            ao.finish();
        });
        write_id_name_list(o.field("themes"), self.themes.as_deref(), |t| {
            (&t.id, &t.name)
        });
        write_id_name_list(
            o.field("stateMachines"),
            self.state_machines.as_deref(),
            |s| (&s.id, &s.name),
        );
        if let Some(scripts) = &self.scripts {
            write_seq(o.field("scripts"), scripts, |script, out| {
                let mut so = ObjWriter::new(out);
                write_str(&script.id, so.field("id"));
                write_opt_str(so.field("name"), &script.name);
                if let Some([width, height]) = script.size {
                    write_f32(width, so.field("width"));
                    write_f32(height, so.field("height"));
                }
                if !script.inputs.is_empty() {
                    write_seq(so.field("inputs"), &script.inputs, write_input);
                }
                so.finish();
            });
        }
        o.finish();
        out
    }
}

fn write_id_name_list<T>(
    out: &mut String,
    list: Option<&[T]>,
    fields: impl Fn(&T) -> (&String, &Option<String>),
) {
    match list {
        None => out.push_str("null"),
        Some(items) => write_seq(out, items, |item, out| {
            let (id, name) = fields(item);
            let mut o = ObjWriter::new(out);
            write_str(id, o.field("id"));
            write_opt_str(o.field("name"), name);
            o.finish();
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: &str = r##"{"version":"2","generator":"g","initial":{"animation":"a1","stateMachine":"sm1"},"animations":[{"id":"a1","name":"First","themes":["t1"],"background":"#fff","initialTheme":"t1"},{"id":"a2","name":null,"themes":null,"background":null,"initialTheme":null}],"themes":[{"id":"t1","name":"Light"}],"stateMachines":[{"id":"sm1","name":null}]}"##;

    #[test]
    fn manifest_round_trips_byte_equal() {
        let m = Manifest::from_json(FULL).expect("parse");
        assert_eq!(m.to_json(), FULL);
    }

    #[test]
    fn manifest_parses_fields() {
        let m = Manifest::from_json(FULL).unwrap();
        assert_eq!(m.version.as_deref(), Some("2"));
        assert_eq!(m.initial.as_ref().unwrap().animation.as_deref(), Some("a1"));
        assert_eq!(m.animations.len(), 2);
        assert_eq!(
            m.animations[0].themes.as_deref(),
            Some(&["t1".to_string()][..])
        );
        assert_eq!(m.themes.as_ref().unwrap()[0].name.as_deref(), Some("Light"));
        assert_eq!(m.state_machines.as_ref().unwrap()[0].id, "sm1");
    }

    #[test]
    fn minimal_manifest_serializes_nulls() {
        let m = Manifest::from_json(r##"{"animations":[{"id":"a"}]}"##).unwrap();
        assert_eq!(
            m.to_json(),
            r##"{"version":null,"generator":null,"initial":null,"animations":[{"id":"a","name":null,"themes":null,"background":null,"initialTheme":null}],"themes":null,"stateMachines":null}"##
        );
    }

    #[test]
    fn missing_animations_is_rejected() {
        assert!(Manifest::from_json(r##"{"version":"2"}"##).is_none());
        assert!(Manifest::from_json("not json").is_none());
    }

    #[test]
    fn animation_without_id_is_rejected() {
        assert!(Manifest::from_json(r##"{"animations":[{"name":"x"}]}"##).is_none());
    }

    #[test]
    fn scripts_round_trip_byte_equal() {
        const SCRIPTS: &str = r##"{"version":"2","generator":null,"initial":{"animation":null,"stateMachine":null,"script":"game"},"animations":[],"themes":null,"stateMachines":null,"scripts":[{"id":"game","name":"Coins","width":800,"height":600.5},{"id":"other","name":null}]}"##;

        let m = Manifest::from_json(SCRIPTS).unwrap();
        assert_eq!(m.to_json(), SCRIPTS);
        assert_eq!(m.initial.unwrap().script.as_deref(), Some("game"));
        let sizes: Vec<_> = m.scripts.unwrap().iter().map(|s| s.size).collect();
        assert_eq!(sizes, [Some([800.0, 600.5]), None]);
    }

    #[test]
    fn inputs_round_trip_byte_equal() {
        const INPUTS: &str = r##"[{"id":"speed","name":"Speed","description":"How fast","group":"Play","type":"number","value":200.5,"min":-1,"max":500,"step":0.1,"unit":"px/s"},{"id":"night","name":null,"type":"boolean","value":true},{"id":"accent","name":null,"type":"color","value":"#FFC82880"},{"id":"level","name":null,"type":"choice","value":4,"options":[{"value":0,"name":"Easy"},{"value":4,"name":null}]},{"id":"player","name":null,"type":"text","value":"Ada \"é\"","maxLength":12},{"id":"sales","name":null,"type":"numbers","value":[3,0.5,-8]},{"id":"over","name":null,"type":"trigger","readonly":true}]"##;

        let text = format!(
            r##"{{"version":null,"generator":null,"initial":null,"animations":[],"themes":null,"stateMachines":null,"scripts":[{{"id":"a","name":null,"inputs":{INPUTS}}}]}}"##
        );
        let m = Manifest::from_json(&text).unwrap();
        assert_eq!(m.to_json(), text);
        let inputs = &m.scripts.unwrap()[0].inputs;
        assert_eq!(inputs[2].value, ManifestInputValue::Color(0xFFC8_2880));
        assert_eq!(inputs[3].value, ManifestInputValue::Choice(4));
        assert!(inputs[6].readonly && !inputs[0].readonly);
    }

    /// The kind, and nothing else, says what an input is.
    #[test]
    fn an_input_starts_as_nothing_and_one_that_is_wrong_is_left_out() {
        let inputs = |inputs: &str| {
            let text =
                format!(r##"{{"animations":[],"scripts":[{{"id":"a","inputs":{inputs}}}]}}"##);
            Manifest::from_json(&text).unwrap().scripts.unwrap()[0]
                .inputs
                .clone()
        };
        let options = r##""options":[7,{"name":"no value"},{"value":-1},{"value":3},{"value":0}]"##;
        for (ty, value) in [
            ("number", ManifestInputValue::Number(0.0)),
            ("boolean", ManifestInputValue::Boolean(false)),
            ("color", ManifestInputValue::Color(0x0000_00FF)),
            ("choice", ManifestInputValue::Choice(3)),
            ("text", ManifestInputValue::Text(String::new())),
            ("trigger", ManifestInputValue::Trigger),
            ("numbers", ManifestInputValue::Numbers(Vec::new())),
        ] {
            let one = |more: &str| {
                inputs(&format!(
                    r##"[{{"id":"a","type":"{ty}",{options}{more}}}]"##
                ))
            };
            assert_eq!(one("")[0].value, value);
            assert_eq!(one(r##","value":null"##)[0].value, value);
            // An object is a value of none of them.
            let is_wrong = ty != "trigger";
            assert_eq!(one(r##","value":{}"##).is_empty(), is_wrong, "{ty}");
        }

        for wrong in [
            r##"{"type":"number"}"##,
            r##"{"id":"a"}"##,
            r##"{"id":"a\u0000b","type":"number"}"##,
            r##"{"id":"a","type":"vector"}"##,
            r##"{"id":"a","type":"number","value":1e39}"##,
            r##"{"id":"a","type":"numbers","value":[1,"2"]}"##,
            r##"{"id":"a","type":"color","value":"#FFF"}"##,
            r##"{"id":"a","type":"color","value":"#+12345"}"##,
            r##"{"id":"a","type":"choice"}"##,
            r##"{"id":"a","type":"choice","value":2,"options":[{"value":1}]}"##,
        ] {
            assert_eq!(inputs(&format!("[{wrong}]")), [], "{wrong}");
        }
        assert_eq!(inputs("7"), []);

        // The first of an id, and no more than there may be.
        let many: Vec<_> = (0..300)
            .map(|nth| {
                format!(
                    r##"{{"id":"{}","type":"number","value":{nth}}}"##,
                    nth / 2 * 2
                )
            })
            .chain((0..300).map(|nth| format!(r##"{{"id":"b{nth}","type":"text"}}"##)))
            .collect();
        let many = inputs(&format!("[{}]", many.join(",")));
        assert_eq!(many.len(), MAX_INPUTS);
        assert_eq!(many[1].value, ManifestInputValue::Number(2.0));
    }

    #[test]
    fn a_script_that_is_wrong_is_left_out() {
        let m = Manifest::from_json(
            r##"{"initial":{"animation":"a","script":7},"animations":[{"id":"a"}],"scripts":[
                {"name":"no id"}, 7, {"id":"b","name":7,"width":800}, {"id":"c","width":-1,"height":600},
                {"id":"d","width":"800","height":600}, {"id":"e","width":1e39,"height":600}]}"##,
        )
        .unwrap();
        let initial = m.initial.unwrap();
        assert_eq!(
            (initial.animation.as_deref(), initial.script),
            (Some("a"), None)
        );
        let scripts: Vec<_> = m
            .scripts
            .unwrap()
            .into_iter()
            .map(|s| (s.id, s.name, s.size))
            .collect();
        assert_eq!(
            scripts,
            ["b", "c", "d", "e"].map(|id| (id.to_owned(), None, None))
        );

        for scripts in ["7", "null", "{}"] {
            let text = format!(r##"{{"animations":[{{"id":"a"}}],"scripts":{scripts}}}"##);
            assert!(Manifest::from_json(&text).unwrap().scripts.is_none());
        }
    }

    #[test]
    fn wrong_typed_initial_is_rejected() {
        assert!(Manifest::from_json(r##"{"initial":"oops","animations":[{"id":"a"}]}"##).is_none());
        assert!(Manifest::from_json(r##"{"initial":null,"animations":[{"id":"a"}]}"##).is_some());
    }
}
