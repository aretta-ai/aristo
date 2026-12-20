#[path = "../skills/pi/render.rs"]
mod render;

#[test]
fn every_adapter_renders() {
    for skill in crate::skills::bundled() {
        let rendered = render::render(skill);
        assert!(rendered.starts_with(&format!("name: {}\n", skill.name)));
    }
}
