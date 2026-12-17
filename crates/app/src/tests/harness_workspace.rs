//! The Harness workspace shell: picker order, mode and title, ribbon handles, and the New harness
//! button, which runs `harness.create` as one undo step through the shared session.
use super::{
    assembly_export::{command, live_click},
    *,
};
use pcbcraft_engine::harness::commands::LIST;

/// A project open in the Schematic workspace, with live control running as an MCP client sees it.
fn project() -> Harness<'static, PcbApp> {
    let mut h = harness();
    h.state_mut().run("project.new", &json!({}));
    let ctx = h.ctx.clone();
    h.state_mut().live_control = Some(crate::live_control::LiveControl::start(&ctx).unwrap());
    h.state_mut().automation.observing = true;
    h.run();
    h
}

/// Enter the Harness workspace through the live `app.set_workspace` command.
fn enter(h: &mut Harness<'_, PcbApp>) {
    command(h, "app.set_workspace", json!({"workspace":"harness"})).unwrap();
    h.run();
}

/// The number of harnesses `harness.list` reports.
fn harness_count(h: &mut Harness<'_, PcbApp>) -> usize {
    command(h, LIST, json!({})).unwrap()["harnesses"].as_array().unwrap().len()
}

#[test]
fn harness_workspace_is_listed_last() {
    // Last, so the rows existing users know keep their place in the picker.
    let entry = crate::WORKSPACES.entries.last().unwrap();
    assert_eq!(entry.id, "harness");
    assert_eq!((entry.title, entry.tabs), ("Harness", Some("Capture · Layout · Analyze · Outputs · View")));
}

#[test]
fn set_workspace_harness_opens_mode_and_title() {
    let mut h = project();
    command(&mut h, "app.set_workspace", json!({"workspace":"harness"})).unwrap();
    // Step one frame at a time: `run` keeps only its last frame's output, and the title is sent once.
    let mut titles = Vec::new();
    for _ in 0..3 {
        h.step();
        if let Some(output) = h.output().viewport_output.get(&egui::ViewportId::ROOT) {
            titles.extend(output.commands.iter().filter_map(|command| match command {
                egui::ViewportCommand::Title(title) => Some(title.clone()),
                _ => None,
            }));
        }
    }
    assert_eq!(titles, ["Harness — PCBCraft"]);
    let id = h.state().views.active.id();
    assert!(h.state().views.active.harness.is_some());
    assert_eq!(h.state().workspace_key(), "harness");
    assert_eq!(h.state().view_title(id), "Harness");
    let inspected = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(inspected.contains(r#""workspace":"harness""#), "{inspected}");
}

#[test]
fn harness_ribbon_publishes_handles() {
    let mut h = project();
    enter(&mut h);
    let tabs = command(&mut h, "ui.handles", json!({"window":0,"prefix":"tab:"})).unwrap();
    let names: Vec<_> = tabs["handles"].as_array().unwrap().iter().filter_map(|item| item["name"].as_str()).collect();
    for tab in ["tab:Capture", "tab:Layout", "tab:Analyze", "tab:Outputs", "tab:View"] {
        assert!(names.contains(&tab), "{tab} missing from {names:?}");
    }
    let tools = command(&mut h, "ui.handles", json!({"window":0,"prefix":"toolbar:Harness:"})).unwrap();
    assert!(
        tools["handles"].as_array().unwrap().iter().any(|item| item["name"] == "toolbar:Harness:New harness" && item["enabled"] == true),
        "{tools}"
    );
}

#[test]
fn new_harness_button_runs_engine_command() {
    let mut h = project();
    enter(&mut h);
    assert_eq!(harness_count(&mut h), 0);
    live_click(&mut h, "toolbar:Harness:New harness");
    assert_eq!(harness_count(&mut h), 1);
    let listed = command(&mut h, LIST, json!({})).unwrap();
    assert_eq!(listed["harnesses"][0]["name"], "Harness 1");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(harness_count(&mut h), 0);
}

#[test]
fn empty_state_creates_a_harness_or_opens_the_schematic() {
    let mut h = project();
    enter(&mut h);
    click(&mut h, "Open schematic");
    assert_eq!(h.state().workspace_key(), "schematic");
    enter(&mut h);
    h.get_all_by_label("New harness").last().unwrap().click();
    h.run();
    assert_eq!(harness_count(&mut h), 1);
}
