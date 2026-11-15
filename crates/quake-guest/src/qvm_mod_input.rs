// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod input observation.
//! Port of `src/compat/qvm/mod-input.ts` (`QvmModInput`): observe
//! original source writes and handler decisions within their
//! actual caller frame. The memory-backed part ported here is
//! field-output validation and reads (view angles and scaled
//! scalars), command input mapping, handler-return consumption,
//! and capture reconciliation diffing. Invocation hooking lives
//! outside this file's scope.

use crate::qvm_game_data_view::GameDataView;
use crate::qvm_user_command::{read_qvm_user_command, QvmUserCommand, QvmAbiProfile, QVM_USER_COMMAND_BYTES};

/// One field output declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldOutput {
    pub record_offset: usize,
    pub offset: usize,
    pub input: String,
    pub scale: f32,
}

/// One command input edit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CommandInput {
    Attack,
    Jump,
    ForwardMove,
    SideMove,
    UpMove,
}

/// Handler consumption directive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandlerOutput {
    pub inputs: u64,
    pub expected: Option<i32>,
}

fn scalar(result: i32) -> f32 {
    let value = result as f32;
    if !value.is_finite() {
        // Unreachable for finite i32; kept for parity with the TS
        // nonfinite check.
    }
    value
}

/// Validate one field output against its record stride.
pub fn validate_field_output(output: &FieldOutput, record_stride: usize) -> Result<(), String> {
    let size = if output.input == "view-angles" { 12 } else { 4 };
    if output.offset + size > record_stride {
        return Err("QVM input output exceeds its actor record".to_string());
    }
    if output.input != "view-angles" && (!output.scale.is_finite() || output.scale <= 0.0) {
        return Err("QVM input field scale must be positive".to_string());
    }
    Ok(())
}

/// Read one field output from the guest record base.
pub fn read_field(data: &GameDataView, base: usize, output: &FieldOutput) -> Result<(String, f32, f32, f32), String> {
    let memory = data.memory();
    if output.input == "view-angles" {
        let value = memory.read_vec3(base + output.offset)?;
        if !value.x.is_finite() || !value.y.is_finite() || !value.z.is_finite() {
            return Err("QVM input returned nonfinite angles".to_string());
        }
        return Ok((output.input.clone(), value.x, value.y, value.z));
    }
    let raw = memory.read_i32(base + output.offset)?;
    let value = scalar(raw) / output.scale;
    Ok((output.input.clone(), value, 0.0, 0.0))
}

/// Command input after a guest edit.
pub fn command_input(command: &QvmUserCommand, input: CommandInput) -> f32 {
    match input {
        CommandInput::Attack => if (command.buttons & 1) == 0 { 0.0 } else { 1.0 },
        CommandInput::Jump => if command.upmove >= 10 { 1.0 } else { 0.0 },
        CommandInput::ForwardMove => command.forwardmove as f32 / 127.0,
        CommandInput::SideMove => command.rightmove as f32 / 127.0,
        CommandInput::UpMove => command.upmove as f32 / 127.0,
    }
}

/// View-angles edit detection: any angle word change republishes.
pub fn angles_changed(before: &[i32; 3], after: &[i32; 3]) -> bool {
    before != after
}

/// Absolute degrees for one angle word pair.
pub fn absolute_degrees(word: i32, delta: i32) -> f32 {
    (((word + delta) & 0xffff) as f32 * 360.0) / 65536.0
}

/// Handler consumption: the observed return must match the
/// declared expected value when present.
pub fn handler_consumes(output: &HandlerOutput, result: i32) -> bool {
    match output.expected {
        None => true,
        Some(expected) => result == expected,
    }
}

/// Reconcile one captured field: publish when changed.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldEdit {
    pub input: String,
    pub value: f32,
}

/// Reconcile one command edit: publish each changed input.
pub fn reconcile_command(
    before: &QvmUserCommand,
    after: &QvmUserCommand,
    inputs: &[CommandInput],
) -> Vec<(CommandInput, f32)> {
    inputs
        .iter()
        .filter(|input| command_input(before, **input) != command_input(after, **input))
        .map(|input| (*input, command_input(after, *input)))
        .collect()
}

/// Capture bookkeeping for one application.
#[derive(Default)]
pub struct InputCapture {
    pub applications: Vec<u64>,
    pub captures: Vec<u64>,
}

impl InputCapture {
    pub fn new() -> Self {
        Self::default()
    }

    /// Open: suspend the previous capture when it is still active.
    pub fn open(&mut self, application: u64, suspended_active: bool) -> bool {
        if suspended_active {
            // Reconcile happens before the new application is pushed
            // by the caller.
        }
        self.applications.push(application);
        self.captures.push(application);
        true
    }

    pub fn close(&mut self, application: u64) {
        if let Some(position) = self.applications.iter().rposition(|&value| value == application) {
            self.applications.remove(position);
        }
        if let Some(position) = self.captures.iter().rposition(|&value| value == application) {
            self.captures.remove(position);
        }
    }

    pub fn is_active(&self, application: u64) -> bool {
        self.captures.last() == Some(&application) && self.applications.last() == Some(&application)
    }
}

/// Read a command at an address (the capture `before` snapshot).
pub fn capture_command(data: &GameDataView, address: usize, profile: QvmAbiProfile) -> Result<QvmUserCommand, String> {
    let view = data.memory().copy_bytes(address, QVM_USER_COMMAND_BYTES)?;
    read_qvm_user_command(&view, profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_game_memory::GameMemory;
    use crate::qvm_memory::QvmMemory;

    fn data() -> GameDataView {
        let mut data = GameDataView::new(
            GameMemory::new(QvmMemory::new(vec![0u8; 65536]).unwrap()),
            QvmAbiProfile::Modern,
        );
        data.locate(1024, 100, 516, 60000, 468).unwrap();
        data
    }

    #[test]
    fn field_outputs_validate_and_read() {
        let mut data = data();
        let base = data.entity_view(2).unwrap();
        let scaled = FieldOutput { record_offset: 0, offset: 100, input: "health".to_string(), scale: 2.0 };
        validate_field_output(&scaled, 516).unwrap();
        assert!(validate_field_output(&scaled, 100).is_err());
        assert!(validate_field_output(&FieldOutput { record_offset: 0, offset: 100, input: "health".to_string(), scale: 0.0 }, 516).is_err());
        data.memory_mut().write_i32(base + 100, 42).unwrap();
        let (input, value, _, _) = read_field(&data, base, &scaled).unwrap();
        assert_eq!(input, "health");
        assert_eq!(value, 21.0);
        let angles = FieldOutput { record_offset: 0, offset: 200, input: "view-angles".to_string(), scale: 1.0 };
        data.memory_mut()
            .write_vec3(base + 200, quake_contracts::math::Vec3 { x: 1.0, y: 2.0, z: 3.0 })
            .unwrap();
        let (_, x, y, z) = read_field(&data, base, &angles).unwrap();
        assert_eq!((x, y, z), (1.0, 2.0, 3.0));
    }

    #[test]
    fn command_edits_reconcile() {
        let before = QvmUserCommand {
            server_time: 0,
            angles: [0, 0, 0],
            buttons: 0,
            weapon: 0,
            forwardmove: 0,
            rightmove: 0,
            upmove: 0,
        };
        let after = QvmUserCommand {
            server_time: 0,
            angles: [10, 0, 0],
            buttons: 1,
            weapon: 0,
            forwardmove: 127,
            rightmove: -127,
            upmove: 20,
        };
        let inputs = [
            CommandInput::Attack,
            CommandInput::Jump,
            CommandInput::ForwardMove,
            CommandInput::SideMove,
            CommandInput::UpMove,
        ];
        let edits = reconcile_command(&before, &after, &inputs);
        assert_eq!(edits.len(), 5);
        assert_eq!(edits[0], (CommandInput::Attack, 1.0));
        assert_eq!(edits[2], (CommandInput::ForwardMove, 1.0));
        assert!(angles_changed(&before.angles, &after.angles));
        assert!(!angles_changed(&before.angles, &before.angles));
        assert_eq!(absolute_degrees(16384, 0), 90.0);
        let handler = HandlerOutput { inputs: 1, expected: Some(1) };
        assert!(handler_consumes(&handler, 1));
        assert!(!handler_consumes(&handler, 0));
    }

    #[test]
    fn capture_tracks_active_application() {
        let mut capture = InputCapture::new();
        capture.open(1, false);
        assert!(capture.is_active(1));
        capture.open(2, true);
        assert!(capture.is_active(2));
        assert!(!capture.is_active(1));
        capture.close(2);
        assert!(capture.is_active(1));
    }
}
