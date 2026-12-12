#[test]
fn wgsl_parses() {
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    for shader in [super::SHADER, super::PRESENT_SHADER] {
        match naga::front::wgsl::parse_str(shader) {
            Ok(module) => {
                let mut validator = Validator::new(ValidationFlags::all(), Capabilities::all());
                if let Err(error) = validator.validate(&module) {
                    panic!("validation: {error:?}");
                }
            }
            Err(error) => panic!("parse: {}", error.emit_to_string(shader)),
        }
    }
}
