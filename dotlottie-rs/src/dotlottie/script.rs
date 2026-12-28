use super::{manifest::write_opt_str, Manifest};
use crate::json::{
    array_of, array_of_supported, opt, write_f32, write_seq, write_str, ObjWriter, Value,
};

#[derive(Debug, Clone)]
pub struct ManifestScript {
    pub id: String,
    pub name: Option<String>,
    pub size: Option<[f32; 2]>,
    pub inputs: Vec<ManifestInput>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ManifestInput {
    pub id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub group: Option<String>,
    pub readonly: bool,
    pub value: ManifestInputValue,
    pub min: Option<f32>,
    pub max: Option<f32>,
    pub step: Option<f32>,
    pub unit: Option<String>,
    pub max_length: Option<u32>,
    pub options: Vec<ManifestInputOption>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ManifestInputValue {
    Number(f32),
    Boolean(bool),
    Color(u32),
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

impl Manifest {
    pub(super) fn has_script_alone(&self) -> bool {
        let initial = self.initial.as_ref();
        let has_scripts = || self.scripts.as_ref().is_some_and(|all| !all.is_empty());

        initial.is_some_and(|initial| initial.script.is_some())
            || self.animations.is_empty() && has_scripts()
    }
}

const MAX_INPUTS: usize = 256;

pub(super) fn read(v: &Value) -> Option<ManifestScript> {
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

pub(super) fn write(script: &ManifestScript, out: &mut String) {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
