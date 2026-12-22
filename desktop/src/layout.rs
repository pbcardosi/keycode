//! Where every control sits. Edit the numbers, or paste a new layout over this file.

pub enum Ctl { Frame, Label, TextBox, Button, ComboBox, CheckBox, ListBox }

pub struct Control {
    pub name: &'static str, pub kind: Ctl, pub caption: &'static str,
    pub left: i32, pub top: i32, pub width: i32, pub height: i32,
}

pub const FORM_CAPTION: &str = "Providers";
pub const FORM_SIZE: (i32, i32) = (672, 464);

pub const CONTROLS: &[Control] = &[
    Control { name: "fraProviders", kind: Ctl::Frame, caption: "Providers", left: 8, top: 16, width: 216, height: 296 },
    Control { name: "fraDetail", kind: Ctl::Frame, caption: "Selected provider", left: 240, top: 16, width: 424, height: 296 },
    Control { name: "lstProviders", kind: Ctl::ListBox, caption: "", left: 16, top: 32, width: 200, height: 200 },
    Control { name: "cmdUse", kind: Ctl::Button, caption: "Use this provider", left: 16, top: 240, width: 200, height: 28 },
    Control { name: "cmdAdd", kind: Ctl::Button, caption: "Add", left: 16, top: 276, width: 96, height: 28 },
    Control { name: "cmdRemove", kind: Ctl::Button, caption: "Remove", left: 120, top: 276, width: 96, height: 28 },
    Control { name: "lblId", kind: Ctl::Label, caption: "Name", left: 256, top: 32, width: 72, height: 24 },
    Control { name: "txtId", kind: Ctl::TextBox, caption: "", left: 336, top: 32, width: 136, height: 24 },
    Control { name: "cboKind", kind: Ctl::ComboBox, caption: "", left: 480, top: 32, width: 176, height: 24 },
    Control { name: "lblKey", kind: Ctl::Label, caption: "API key", left: 256, top: 64, width: 72, height: 24 },
    Control { name: "txtKey", kind: Ctl::TextBox, caption: "", left: 336, top: 64, width: 240, height: 24 },
    Control { name: "chkShow", kind: Ctl::CheckBox, caption: "Show", left: 592, top: 64, width: 64, height: 24 },
    Control { name: "lblUrl", kind: Ctl::Label, caption: "Endpoint", left: 256, top: 96, width: 72, height: 24 },
    Control { name: "txtUrl", kind: Ctl::TextBox, caption: "", left: 336, top: 96, width: 320, height: 24 },
    Control { name: "chkLocal", kind: Ctl::CheckBox, caption: "Runs locally (no key needed)", left: 336, top: 128, width: 320, height: 24 },
    Control { name: "lblModels", kind: Ctl::Label, caption: "Models", left: 256, top: 160, width: 72, height: 24 },
    Control { name: "lstModels", kind: Ctl::ListBox, caption: "", left: 336, top: 160, width: 224, height: 104 },
    Control { name: "cmdPrev", kind: Ctl::Button, caption: "Previous", left: 568, top: 160, width: 88, height: 28 },
    Control { name: "cmdNext", kind: Ctl::Button, caption: "Next", left: 568, top: 196, width: 88, height: 28 },
    Control { name: "cmdDelModel", kind: Ctl::Button, caption: "Remove", left: 568, top: 232, width: 88, height: 28 },
    Control { name: "txtModel", kind: Ctl::TextBox, caption: "", left: 336, top: 276, width: 224, height: 24 },
    Control { name: "cmdAddModel", kind: Ctl::Button, caption: "Add model", left: 568, top: 274, width: 88, height: 28 },
    Control { name: "fraCheck", kind: Ctl::Frame, caption: "Ready to run?", left: 8, top: 328, width: 656, height: 88 },
    Control { name: "lstProblems", kind: Ctl::ListBox, caption: "", left: 16, top: 344, width: 640, height: 64 },
    Control { name: "cmdSave", kind: Ctl::Button, caption: "Save", left: 464, top: 424, width: 96, height: 32 },
    Control { name: "cmdRevert", kind: Ctl::Button, caption: "Revert", left: 568, top: 424, width: 96, height: 32 },
];
