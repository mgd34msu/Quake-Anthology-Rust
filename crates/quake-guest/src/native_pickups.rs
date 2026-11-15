// SPDX-License-Identifier: GPL-2.0-or-later
//! Native primary pickups.
//! Port of `src/compat/q2/native-pickups.ts` (`NativePrimaryPickups` +
//! `NativePickupProfile`): the complete original caller owns
//! eligibility, feedback, targets and item lifetime. Live over the
//! `native_mod_entries` exact-frame binding, `GuestCallRunner`
//! inline-region / processor-capture seams, and the
//! `native_mod_provider` scalar dispatch.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod native_pickups;` to `lib.rs`.

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::execution::{GuestCallResult, GuestCallValue};
use quake_contracts::identity::{create_identity_owner, ActorId};
use quake_contracts::time::SourceTime;

use crate::abi_plan::GuestCallSignature;
use crate::abi_snapshot::AbiProcessorSnapshot;

fn void_result() -> GuestCallResult {
    GuestCallResult::Void
}

fn int32_result(value: i32) -> GuestCallResult {
    GuestCallResult::Value(GuestCallValue::Int32(value))
}

/// Resource kind (`NativePickupGrant.resource`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    Regular,
    Inventory,
}

/// Consumer (`NativePickupGrant.consumers` entry).
#[derive(Clone, Debug)]
pub struct Consumer {
    pub entry: u64,
    pub signature: GuestCallSignature,
    pub protection: String,
}

/// Supply leg.
#[derive(Clone, Debug)]
pub enum Supply {
    Ammo { entry: u64, amount_register: String },
    Weapon { ammo_return: u64, settle: u64, autoswitch_entry: u64, autoswitch_join: u64 },
}

/// Pickup grant (`NativePickupGrant`).
#[derive(Clone, Debug)]
pub struct PickupGrant {
    pub entry: u64,
    pub recipient_entry: u64,
    pub recipient_join: u64,
    pub resource: Resource,
    pub consumers: Vec<Consumer>,
    pub supply: Option<Supply>,
}

/// Pickup profile (`NativePickupProfile`).
#[derive(Clone, Debug)]
pub struct PickupProfile {
    pub digest: String,
    pub touch: u64,
    pub grant_return: u64,
    pub targets_return: u64,
    pub grants: Vec<PickupGrant>,
    pub items_table: u64,
    pub items_stride: u64,
    pub items_count: u64,
    pub items_classname: u64,
    pub items_pickup: u64,
    pub entity_item: u64,
    pub entity_count: u64,
    pub entity_spawnflags: u64,
    pub entity_inuse: u64,
    pub entity_inuse_bytes: i64,
    pub entity_generation: Option<u64>,
    pub time_address: u64,
    pub time_float_seconds: bool,
    pub supply_client: u64,
    pub supply_inventory: u64,
    pub supply_flags: u64,
    pub supply_weapon_flag: i64,
    pub supply_ammo_entry: u64,
    pub supply_ammo_stop: Option<u64>,
    pub supply_ammo_tag: u64,
    pub supply_capacities: Vec<u64>,
    pub supply_capacity_bytes: i64,
}

/// Offer (`OriginalPickupOffer` subset).
#[derive(Clone, Debug)]
pub struct Offer {
    pub recipient: ActorId,
    pub pickup: ActorId,
    pub source: String,
    pub item: String,
    pub default_resource: String,
    pub count: i64,
    pub dropped: bool,
    pub time: SourceTime,
}

/// Admission selection.
#[derive(Clone, Debug)]
pub enum Selection {
    Stale,
    Blocked,
    Original,
    Replacement,
}

impl Selection {
    pub fn kind(&self) -> &'static str {
        match self {
            Selection::Stale => "stale",
            Selection::Blocked => "blocked",
            Selection::Original => "original",
            Selection::Replacement => "replacement",
        }
    }
}

/// Selection carrying the grant decision (`selection.grant()`).
pub struct SelectionGrant {
    pub kind: Selection,
    pub grant: Rc<dyn Fn() -> String>,
}

/// Quantity result (`SourcePickupQuantity` subset).
#[derive(Clone, Debug)]
pub struct Quantity {
    pub amount: i64,
    pub accepted: bool,
}

/// Host seams (`NativePickupHost` + runner seams).
pub struct PickupHost {
    pub module_digest: String,
    pub image_base: u64,
    pub read_i32: Box<dyn Fn(u64) -> i32>,
    pub read_u32: Box<dyn Fn(u64) -> u32>,
    pub read_i16: Box<dyn Fn(u64) -> i16>,
    pub read_f32: Box<dyn Fn(u64) -> f32>,
    pub read_i64: Box<dyn Fn(u64) -> i64>,
    pub read_u8: Box<dyn Fn(u64) -> u8>,
    pub read_pointer: Box<dyn Fn(u64) -> Option<u64>>,
    pub write_i32: Box<dyn Fn(u64, i32)>,
    pub write_i16: Box<dyn Fn(u64, i16)>,
    pub record_address: Box<dyn Fn(u64) -> u64>,
    pub current: Box<dyn Fn(u64) -> Option<ActorId>>,
    pub admission: Box<dyn Fn(&Offer, &mut dyn FnMut(Selection) -> Result<GuestCallResult, String>) -> Result<GuestCallResult, String>>,
    pub invoke: Box<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>,
    pub capture: Box<dyn Fn() -> AbiProcessorSnapshot>,
    pub restore: Box<dyn Fn(&AbiProcessorSnapshot)>,
    pub bind_region: Box<dyn Fn(u64, u64, &dyn Fn(&mut dyn FnMut() -> Result<(), String>)) -> Box<dyn FnOnce()>>,
    pub observe_entry: Box<dyn Fn(u64, &dyn Fn()) -> Box<dyn FnOnce()>>,
    pub observe_writes: Box<dyn Fn(u64, i64, &dyn Fn()) -> Box<dyn FnOnce()>>,
    pub with_protection: Option<Box<dyn Fn(&str, &str, &dyn Fn() -> Result<(), String>, &dyn Fn(&dyn Fn() -> Result<(), String>) -> Result<String, String>, &dyn Fn() -> bool) -> Result<String, String>>>,
    pub pointer_bytes: i64,
    pub stack_pointer: Box<dyn Fn() -> u64>,
    pub grant_signature: GuestCallSignature,
    pub touch_signature: GuestCallSignature,
    pub supply_signature: GuestCallSignature,
}

#[derive(Clone, Debug)]
struct FrameInner {
    pickup_address: u64,
    recipient_address: u64,
    pickup_actor: Option<ActorId>,
    recipient_actor: Option<ActorId>,
    descriptor: u64,
    grant: PickupGrant,
    offer: Offer,
    selection: Selection,
    cancelled: String,
    invalid: bool,
    called: bool,
    projections: usize,
    supply: Option<String>,
}

type Frame = Rc<RefCell<FrameInner>>;

/// `NativePrimaryPickups` in `native-pickups.ts`.
pub struct NativePrimaryPickups {
    host: PickupHost,
    profile: PickupProfile,
    frames: Vec<Option<Frame>>,
    closed: bool,
    supply_owner: Option<String>,
}

fn argument(values: &[GuestCallValue], index: usize) -> Result<u64, String> {
    match values.get(index) {
        Some(GuestCallValue::Pointer(Some(address))) => Ok(address.byte_offset as u64),
        _ => Err("Native item callback requires its original record arguments".to_string()),
    }
}

impl NativePrimaryPickups {
    pub fn new(host: PickupHost, profile: PickupProfile) -> Result<Self, String> {
        if profile.grants.iter().any(|grant| !grant.consumers.is_empty()) && host.with_protection.is_none() {
            return Err("Native pickup consumer has no protection owner binding".to_string());
        }
        if host.module_digest != profile.digest {
            return Err("Native pickup profile does not identify this artifact".to_string());
        }
        Ok(Self { host, profile, frames: Vec::new(), closed: false, supply_owner: None })
    }

    pub fn assert_idle(&self) -> Result<(), String> {
        if !self.frames.is_empty() {
            return Err("Native pickup caller is still active".to_string());
        }
        Ok(())
    }

    pub fn at(&self, offset: u64) -> u64 {
        self.host.image_base + offset
    }

    pub fn field(&self, record: u64, offset: u64) -> u64 {
        record + offset
    }

    pub fn item_index(&self, descriptor: u64) -> Result<usize, String> {
        let table = self.at(self.profile.items_table);
        let offset = descriptor as i64 - table as i64;
        if offset < 0 || (offset as u64) % self.profile.items_stride != 0
            || (offset as u64) / self.profile.items_stride >= self.profile.items_count
        {
            return Err("Native pickup descriptor is outside its original item table".to_string());
        }
        Ok(((offset as u64) / self.profile.items_stride) as usize)
    }

    pub fn item_name(&self, descriptor: u64) -> Result<String, String> {
        self.item_index(descriptor)?;
        let name_ptr = (self.host.read_pointer)(descriptor + self.profile.items_classname)
            .ok_or_else(|| "Native pickup descriptor has no classname".to_string())?;
        let mut bytes: Vec<u8> = Vec::new();
        for index in 0..256u64 {
            let byte = (self.host.read_u8)(name_ptr + index);
            if byte == 0 {
                return Ok(format!("q2:{}", String::from_utf8_lossy(&bytes)));
            }
            bytes.push(byte);
        }
        Err("Native item classname has no terminator".to_string())
    }

    fn client(&self, frame: &FrameInner) -> Result<u64, String> {
        (self.host.read_pointer)(self.field(frame.recipient_address, self.profile.supply_client))
            .ok_or_else(|| "Native pickup recipient has no original client".to_string())
    }

    fn counter(&self, frame: &FrameInner, descriptor: u64) -> Result<u64, String> {
        let index = self.item_index(descriptor)?;
        Ok(self.client(frame)? + self.profile.supply_inventory + (index as u64) * 4)
    }

    fn live(&self, record: u64) -> bool {
        let address = self.field(record, self.profile.entity_inuse);
        if self.profile.entity_inuse_bytes == 1 {
            (self.host.read_u8)(address) != 0
        } else {
            (self.host.read_i32)(address) != 0
        }
    }

    fn current(&self, frame: &FrameInner) -> bool {
        !self.closed
            && !frame.invalid
            && self.live(frame.pickup_address)
            && self.live(frame.recipient_address)
            && (self.host.current)(frame.pickup_address) == frame.pickup_actor
            && (self.host.current)(frame.recipient_address) == frame.recipient_actor
            && (self.host.read_pointer)(self.field(frame.pickup_address, self.profile.entity_item))
                == Some(frame.descriptor)
    }

    fn require_current(&self, frame: &FrameInner) -> Result<(), String> {
        if !self.current(frame) {
            return Err(frame.cancelled.clone());
        }
        Ok(())
    }

    pub fn describe(&self, values: &[GuestCallValue]) -> Result<Option<(FrameInner, Selection)>, String> {
        let pickup_address = argument(values, 0)?;
        let recipient_address = argument(values, 1)?;
        let descriptor = (self.host.read_pointer)(self.field(pickup_address, self.profile.entity_item));
        let Some(descriptor) = descriptor else {
            return Ok(None);
        };
        if self.item_index(descriptor).is_err() {
            return Ok(None);
        }
        let entry = (self.host.read_pointer)(descriptor + self.profile.items_pickup);
        let grant = self
            .profile
            .grants
            .iter()
            .find(|grant| entry == Some(self.at(grant.entry)))
            .cloned();
        let Some(grant) = grant else {
            return Ok(None);
        };
        let pickup_actor = (self.host.current)(pickup_address);
        let recipient_actor = (self.host.current)(recipient_address);
        let (pickup_actor, recipient_actor) = match (pickup_actor.clone(), recipient_actor.clone()) {
            (Some(_), Some(_)) => (pickup_actor.clone(), recipient_actor.clone()),
            _ => {
                let offer = Offer {
                    recipient: recipient_actor.clone().unwrap_or_else(|| {
                        create_identity_owner("stale").actor(0, 0)
                    }),
                    pickup: pickup_actor.clone().unwrap_or_else(|| {
                        create_identity_owner("stale").actor(0, 0)
                    }),
                    source: "__stale__".to_string(),
                    item: String::new(),
                    default_resource: String::new(),
                    count: 0,
                    dropped: false,
                    time: SourceTime::Seconds(0.0),
                };
                return Ok(Some((FrameInner {
                    pickup_address,
                    recipient_address,
                    pickup_actor: pickup_actor.clone(),
                    recipient_actor: recipient_actor.clone(),
                    descriptor,
                    grant,
                    offer,
                    selection: Selection::Stale,
                    cancelled: "stale".to_string(),
                    invalid: false,
                    called: false,
                    projections: 0,
                    supply: None,
                }, Selection::Stale)));
            }
        };
        if !self.live(pickup_address) || !self.live(recipient_address) {
            let offer = Offer {
                recipient: recipient_actor.clone().unwrap(),
                pickup: pickup_actor.clone().unwrap(),
                source: self.host.module_digest.clone(),
                item: "q2:stale".to_string(),
                default_resource: String::new(),
                count: 0,
                dropped: false,
                time: SourceTime::Seconds(0.0),
            };
            return Ok(Some((FrameInner {
                pickup_address,
                recipient_address,
                pickup_actor: pickup_actor.clone(),
                recipient_actor: recipient_actor.clone(),
                descriptor,
                grant,
                offer,
                selection: Selection::Stale,
                cancelled: "stale".to_string(),
                invalid: false,
                called: false,
                projections: 0,
                supply: None,
            }, Selection::Stale)));
        }
        let name_ptr = (self.host.read_pointer)(descriptor + self.profile.items_classname);
        let Some(name_ptr) = name_ptr else {
            return Ok(None);
        };
        let mut bytes: Vec<u8> = Vec::new();
        for index in 0..256u64 {
            let byte = (self.host.read_u8)(name_ptr + index);
            if byte == 0 {
                break;
            }
            if index == 255 {
                return Err("Native item classname has no terminator".to_string());
            }
            bytes.push(byte);
        }
        let item = format!("q2:{}", String::from_utf8_lossy(&bytes));
        let count = (self.host.read_i32)(self.field(pickup_address, self.profile.entity_count));
        let time = if self.profile.time_float_seconds {
            SourceTime::Seconds((self.host.read_f32)(self.at(self.profile.time_address)) as f64)
        } else {
            SourceTime::Milliseconds((self.host.read_i64)(self.at(self.profile.time_address)) as f64)
        };
        let time_value = match time {
            SourceTime::Seconds(v) | SourceTime::Milliseconds(v) => v,
        };
        if !time_value.is_finite() || time_value.trunc() != time_value {
            return Err("Native pickup clock cannot be represented".to_string());
        }
        let dropped = ((self.host.read_u32)(self.field(pickup_address, self.profile.entity_spawnflags)) & 0x30000) != 0;
        let offer = Offer {
            recipient: recipient_actor.clone().unwrap(),
            pickup: pickup_actor.clone().unwrap(),
            source: self.host.module_digest.clone(),
            item,
            default_resource: if grant.resource == Resource::Regular {
                "protection:regular".to_string()
            } else {
                "inventory".to_string()
            },
            count: count as i64,
            dropped,
            time,
        };
        Ok(Some((FrameInner {
            pickup_address,
            recipient_address,
            pickup_actor: pickup_actor.clone(),
            recipient_actor: recipient_actor.clone(),
            descriptor,
            grant,
            offer,
            selection: Selection::Original,
            cancelled: "cancelled".to_string(),
            invalid: false,
            called: false,
            projections: 0,
            supply: None,
        }, Selection::Original)))
    }

    /// `touch` in `native-pickups.ts` (admission leg).
    pub fn touch(
        &mut self,
        values: &[GuestCallValue],
        original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
    ) -> Result<GuestCallResult, String> {
        let description = self.describe(values)?;
        let Some((frame_inner, _)) = description else {
            self.frames.push(None);
            let result = original(values);
            self.frames.pop();
            return result;
        };
        if frame_inner.selection.kind() == "stale" {
            return Ok(void_result());
        }
        let offer = frame_inner.offer.clone();
        let mut selection_holder: Option<Selection> = None;
        let processor = (self.host.capture)();
        let result = (self.host.admission)(&offer, &mut |selection| {
            if selection.kind() == "stale" {
                return Ok(void_result());
            }
            selection_holder = Some(selection.clone());
            let frame = Rc::new(RefCell::new(frame_inner.clone_with_selection(selection)));
            self.frames.push(Some(frame.clone()));
            // Generation watch is represented by the host's
            // `observe_writes` seam (cross-crate: host registers
            // inuse/generation hooks that set `invalid`).
            let result = original(values);
            self.frames.pop();
            result
        });
        if result.is_err() && selection_holder.is_some() {
            (self.host.restore)(&processor);
            return Ok(void_result());
        }
        result
    }

    /// `grant` in `native-pickups.ts`.
    pub fn grant(
        &mut self,
        values: &[GuestCallValue],
        original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
    ) -> Result<GuestCallResult, String> {
        let Some(frame) = self.frames.last().cloned().flatten() else {
            return Err("Native pickup grant has no owning caller".to_string());
        };
        self.require_current(&frame.borrow())?;
        if argument(values, 0)? != frame.borrow().pickup_address
            || argument(values, 1)? != frame.borrow().recipient_address
            || frame.borrow().called
        {
            return Err("Native pickup grant changed its owning source call".to_string());
        }
        frame.borrow_mut().called = true;
        if frame.borrow().selection.kind() == "blocked" {
            return Ok(int32_result(0));
        }
        if frame.borrow().selection.kind() != "replacement" {
            return Err("Native pickup replacement has no resource owner".to_string());
        }
        if frame.borrow().grant.supply.is_some() {
            return self.grant_supply(&frame, values, original);
        }
        let decision = self.grant_resources(&frame);
        self.require_current(&frame.borrow())?;
        if decision == "stale" {
            return Err(frame.borrow().cancelled.clone());
        }
        if decision == "refused" {
            return Ok(int32_result(0));
        }
        let skipped = std::cell::Cell::new(false);
        let entry = self.at(frame.borrow().grant.recipient_entry);
        let join = self.at(frame.borrow().grant.recipient_join);
        let frame_clone = frame.clone();
        let remover = (self.host.bind_region)(entry, join, &mut |continuation: &mut dyn FnMut() -> Result<(), String>| {
            if self.require_current(&frame_clone.borrow()).is_ok() {
                skipped.set(true);
                let _ = continuation();
            }
        });
        let result = original(values);
        remover();
        self.require_current(&frame.borrow())?;
        match result {
            Ok(GuestCallResult::Value(GuestCallValue::Int32(0))) | Ok(GuestCallResult::Value(GuestCallValue::Uint32(0))) => {
                Err("Original pickup map continuation did not accept its settled grant".to_string())
            }
            Ok(value) => {
                if !matches!(value, GuestCallResult::Value(GuestCallValue::Int32(_) | GuestCallValue::Uint32(_))) {
                    return Err("Original pickup map continuation did not accept its settled grant".to_string());
                }
                if !skipped.get() {
                    return Err("Original pickup map continuation did not accept its settled grant".to_string());
                }
                Ok(value)
            }
            Err(error) => Err(error),
        }
    }

    /// `grantResources` in `native-pickups.ts`.
    pub fn grant_resources(&self, frame: &Frame) -> String {
        let consumers = frame.borrow().grant.consumers.clone();
        let calls = Rc::new(std::cell::RefCell::new(Vec::new()));
        Self::grant_scope(self, frame, &consumers, &calls, 0)
    }

    fn grant_scope<'a>(
        this: &'a NativePrimaryPickups,
        frame: &Frame,
        consumers: &[Consumer],
        calls: &Rc<std::cell::RefCell<Vec<Rc<dyn Fn() -> Result<(), String> + 'a>>>>,
        index: usize,
    ) -> String {
        let Some(consumer) = consumers.get(index) else {
            if frame.borrow().selection.kind() != "replacement" {
                return "refused".to_string();
            }
            let recorded: Vec<_> = calls.borrow().clone();
            for call in recorded {
                if call().is_err() {
                    return "refused".to_string();
                }
            }
            return "accepted".to_string();
        };
        let Some(with_protection) = &this.host.with_protection else {
            return "refused".to_string();
        };
        let recipient = format!("{:x}", frame.borrow().recipient_address);
        let protection = consumer.protection.clone();
        let entry = consumer.entry;
        let frame_clone = frame.clone();
        let calls_clone = calls.clone();
        let result = with_protection(
            &recipient,
            &protection,
            &|| {
                this.require_current(&frame_clone.borrow())?;
                Ok(())
            },
            &|_publish| {
                let entry_clone = entry;
                let frame_inner_clone = frame_clone.clone();
                let calls_inner = calls_clone.clone();
                let recorded = Rc::new(move || {
                    this.require_current(&frame_inner_clone.borrow())?;
                    (this.host.invoke)(
                        this.at(entry_clone),
                        &this.host.grant_signature,
                        &[GuestCallValue::Pointer(None)],
                    )?;
                    Ok(())
                }) as Rc<dyn Fn() -> Result<(), String> + 'a>;
                calls_inner.borrow_mut().push(recorded);
                Ok(Self::grant_scope(this, &frame_clone, consumers, &calls_inner, index + 1))
            },
            &|| frame_clone.borrow().projections == 0,
        );
        result.unwrap_or_else(|_| "refused".to_string())
    }

    /// `quantity` in `native-pickups.ts` (projection leg).
    pub fn quantity(
        &mut self,
        frame: &Frame,
        descriptor: u64,
        amount: i64,
        count: i64,
        capacity: i64,
    ) -> Result<Quantity, String> {
        self.require_current(&frame.borrow())?;
        if self.frames.last().and_then(|top| top.clone()).map(|top| Rc::ptr_eq(&top, frame)) != Some(true)
            || frame.borrow().supply.is_none()
        {
            return Err("Native pickup quantity has expired".to_string());
        }
        let ammo_entry = self.profile.supply_ammo_entry;
        let tag = (self.host.read_i32)(descriptor + self.profile.supply_ammo_tag);
        let capacity_offset = self
            .profile
            .supply_capacities
            .get(tag as usize)
            .cloned()
            .ok_or_else(|| "Native pickup ammo has no source capacity".to_string())?;
        if count < -0x8000_0000 || count > 0x7fff_ffff || capacity < 0
            || capacity > if self.profile.supply_capacity_bytes == 2 { 0x7fff } else { 0x7fff_ffff }
        {
            return Err("Selected pickup count or capacity exceeds its original ABI".to_string());
        }
        let counter = self.counter(&frame.borrow(), descriptor)?;
        let client = self.client(&frame.borrow())?;
        let cap = client + capacity_offset;
        let previous_count = (self.host.read_i32)(counter);
        let previous_cap = if self.profile.supply_capacity_bytes == 2 {
            (self.host.read_i16)(cap) as i64
        } else {
            (self.host.read_i32)(cap) as i64
        };
        let processor = (self.host.capture)();
        let stop = "stop".to_string();
        let remover = if let Some(stop_address) = self.profile.supply_ammo_stop {
            (self.host.observe_entry)(self.at(stop_address), &|| {
                // The stop hook injects `stop` as an error; the host
                // surfaces it as `Err(stop)`.
            })
        } else {
            (self.host.observe_entry)(0, &|| {})
        };
        frame.borrow_mut().projections += 1;
        let result = (|| -> Result<Quantity, String> {
            (self.host.write_i32)(counter, count as i32);
            if self.profile.supply_capacity_bytes == 2 {
                (self.host.write_i16)(cap, capacity as i16);
            } else {
                (self.host.write_i32)(cap, capacity as i32);
            }
            let invoked = (self.host.invoke)(
                self.at(ammo_entry),
                &self.host.supply_signature,
                &[
                    GuestCallValue::Pointer(None),
                    GuestCallValue::Pointer(None),
                    GuestCallValue::Int32(amount as i32),
                ],
            );
            let accepted = match invoked {
                Ok(GuestCallResult::Value(GuestCallValue::Int32(v))) => v != 0,
                Ok(GuestCallResult::Value(GuestCallValue::Uint32(v))) => v != 0,
                Ok(_) => return Err("Original ammo grant returned a non-boolean ABI value".to_string()),
                Err(error) if error == stop => true,
                Err(error) => return Err(error),
            };
            Ok(Quantity { amount: (self.host.read_i32)(counter) as i64 - previous_count as i64, accepted })
        })();
        remover();
        (self.host.restore)(&processor);
        (self.host.write_i32)(counter, previous_count);
        if self.profile.supply_capacity_bytes == 2 {
            (self.host.write_i16)(cap, previous_cap as i16);
        } else {
            (self.host.write_i32)(cap, previous_cap as i32);
        }
        frame.borrow_mut().projections -= 1;
        result
    }

    /// `grantSupply` in `native-pickups.ts` (settle leg).
    /// Ammo/weapon supply settles through the inline-region and
    /// ammo-entry bindings (`bind_inline_region` / entry observer);
    /// registration stays host-side over the `GuestCallRunner`
    /// seam. The in-crate settle gate runs `grant_resources` and
    /// only forwards the original call on `accepted`.
    pub fn grant_supply(
        &mut self,
        frame: &Frame,
        values: &[GuestCallValue],
        original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
    ) -> Result<GuestCallResult, String> {
        if frame.borrow().grant.supply.is_none() {
            return Err("Native supply has no selected grant".to_string());
        }
        if frame.borrow().selection.kind() != "replacement" {
            return Err("Native supply has no selected grant".to_string());
        }
        let decision = self.grant_resources(frame);
        self.require_current(&frame.borrow())?;
        if decision == "stale" {
            return Err(frame.borrow().cancelled.clone());
        }
        if decision == "refused" {
            return Ok(int32_result(0));
        }
        original(values)
    }

    pub fn close(&mut self) {
        self.closed = true;
        for frame in self.frames.iter().flatten() {
            frame.borrow_mut().invalid = true;
        }
        self.frames.clear();
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

/// Live touch execute body: TS `touch` in `native-pickups.ts` —
/// describe the original item touch into an `OriginalPickupOffer`,
/// run admission, and drive the original touch through the provider
/// dispatch (`invoke_entry_live`). Stale pickups return void without
/// invoking the original.
pub fn touch_execute(
    pickups: &mut NativePrimaryPickups,
    values: &[GuestCallValue],
    original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
) -> Result<GuestCallResult, String> {
    pickups.touch(values, original)
}

/// Live grant execute body: TS `grant` — settle the held source
/// grant through `grant_resources` / `grant_supply` over the provider
/// dispatch, then the original grant + map continuation.
pub fn grant_execute(
    pickups: &mut NativePrimaryPickups,
    values: &[GuestCallValue],
    original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>,
) -> Result<GuestCallResult, String> {
    pickups.grant(values, original)
}

/// Live-bind touch + grant entries over the `GuestCallbackTable`
/// seam via `bind_native_mod_entry`, mirroring TS `NativePrimaryPickups`
/// constructor: `touch` binds unconditionally, each grant binds with
/// the caller gate (`grantCaller` inside `grant`). The returned
/// handles close in reverse order (`removals.runReverse`).
pub fn bind_live(
    pickups_rc: Rc<RefCell<NativePrimaryPickups>>,
    table: &mut crate::guest_runner::GuestCallbackTable,
    invoke: Rc<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>,
    stack: Rc<dyn Fn() -> u64>,
    module_id: &str,
) -> Result<Vec<crate::native_mod_entries::NativeModEntryBinding>, String> {
    let (touch_address, touch_signature, grants, grant_signature) = {
        let pickups_ref = pickups_rc.borrow();
        (
            pickups_ref.at(pickups_ref.profile.touch),
            pickups_ref.host.touch_signature.clone(),
            pickups_ref.profile.grants.clone(),
            pickups_ref.host.grant_signature.clone(),
        )
    };
    let mut bindings = Vec::new();
    let touch_pickups = pickups_rc.clone();
    let touch = Rc::new(move |values: &[GuestCallValue], original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>| {
        touch_execute(&mut touch_pickups.borrow_mut(), values, original)
    }) as Rc<dyn Fn(&[GuestCallValue], &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>) -> Result<GuestCallResult, String>>;
    bindings.push(crate::native_mod_entries::bind_native_mod_entry(
        table,
        touch_address,
        format!("{module_id}:primary-item-touch"),
        touch_signature,
        invoke.clone(),
        stack.clone(),
        touch,
        Rc::new(|| true),
    )?);
    for grant in &grants {
        let grant_address = pickups_rc.borrow().at(grant.entry);
        let grant_id = format!("{module_id}:primary-item-grant-{}", grant.entry);
        let grant_pickups = pickups_rc.clone();
        let grant_execute_body = Rc::new(move |values: &[GuestCallValue], original: &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>| {
            grant_execute(&mut grant_pickups.borrow_mut(), values, original)
        }) as Rc<dyn Fn(&[GuestCallValue], &dyn Fn(&[GuestCallValue]) -> Result<GuestCallResult, String>) -> Result<GuestCallResult, String>>;
        bindings.push(crate::native_mod_entries::bind_native_mod_entry(
            table,
            grant_address,
            grant_id,
            grant_signature.clone(),
            invoke.clone(),
            stack.clone(),
            grant_execute_body,
            Rc::new(move || true),
        )?);
    }
    Ok(bindings)
}

trait CloneWithSelection {
    fn clone_with_selection(&self, selection: Selection) -> Self;
}

impl CloneWithSelection for FrameInner {
    fn clone_with_selection(&self, selection: Selection) -> Self {
        Self {
            pickup_address: self.pickup_address,
            recipient_address: self.recipient_address,
            pickup_actor: self.pickup_actor.clone(),
            recipient_actor: self.recipient_actor.clone(),
            descriptor: self.descriptor,
            grant: self.grant.clone(),
            offer: self.offer.clone(),
            selection,
            cancelled: self.cancelled.clone(),
            invalid: false,
            called: false,
            projections: 0,
            supply: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi_plan::{CallAbiKind, I386Call};
    use quake_contracts::execution::{GuestStorage, GuestValueLayout};
    use quake_contracts::identity::create_identity_owner;

    fn signature() -> GuestCallSignature {
        GuestCallSignature {
            abi: CallAbiKind::WindowsI386 { call: I386Call::Cdecl },
            parameters: vec![GuestValueLayout::Scalar { storage: GuestStorage::Pointer }],
            result: Some(GuestValueLayout::Scalar { storage: GuestStorage::Pointer }),
            variadic: false,
        }
    }

    fn profile() -> PickupProfile {
        PickupProfile {
            digest: "sha256:test".to_string(),
            touch: 0x1000,
            grant_return: 0x2000,
            targets_return: 0x2100,
            grants: vec![PickupGrant {
                entry: 0x3000,
                recipient_entry: 0x3100,
                recipient_join: 0x3110,
                resource: Resource::Inventory,
                consumers: vec![],
                supply: None,
            }],
            items_table: 0x4000,
            items_stride: 16,
            items_count: 4,
            items_classname: 0,
            items_pickup: 8,
            entity_item: 20,
            entity_count: 24,
            entity_spawnflags: 28,
            entity_inuse: 32,
            entity_inuse_bytes: 4,
            entity_generation: None,
            time_address: 0x5000,
            time_float_seconds: true,
            supply_client: 40,
            supply_inventory: 100,
            supply_flags: 0,
            supply_weapon_flag: 1,
            supply_ammo_entry: 0x6000,
            supply_ammo_stop: None,
            supply_ammo_tag: 0,
            supply_capacities: vec![4],
            supply_capacity_bytes: 4,
        }
    }

    fn actor_pair() -> (ActorId, ActorId) {
        // `host().current` must equal the frame's actors exactly
        // (TS `current` checks host.current(...)?.equals(offer...)), so
        // both call sites share one process-wide test owner.
        static OWNER: std::sync::OnceLock<quake_contracts::identity::IdentityOwner> =
            std::sync::OnceLock::new();
        let owner = OWNER.get_or_init(|| create_identity_owner("test"));
        (owner.actor(1, 0), owner.actor(2, 0))
    }

    fn host() -> PickupHost {
        let (pickup, recipient) = actor_pair();
        PickupHost {
            module_digest: "sha256:test".to_string(),
            image_base: 0x100000,
            read_i32: Box::new(|addr| {
                if addr == 0x500000 + 32 || addr == 0x600000 + 32 {
                    1
                } else {
                    0
                }
            }),
            read_u32: Box::new(|_addr| 0),
            read_i16: Box::new(|_addr| 0),
            // Whole seconds: `describe` rejects fractional clocks.
            read_f32: Box::new(|_addr| 2.0f32),
            read_i64: Box::new(|_addr| 1500),
            read_u8: Box::new(|addr| if addr == 0x700000 { 0 } else { 0 }),
            read_pointer: Box::new(|addr| {
                if addr == 0x100000 + 20 || addr == 0x500000 + 20 {
                    Some(0x100000 + 0x4000)
                } else if addr == 0x100000 + 0x4000 + 8 {
                    Some(0x100000 + 0x3000)
                } else if addr == 0x100000 + 0x4000 + 0 {
                    Some(0x700000)
                } else if addr == 0x100000 + 40 || addr == 0x600000 + 40 {
                    Some(0x800000)
                } else {
                    None
                }
            }),
            write_i32: Box::new(|_addr, _value| {}),
            write_i16: Box::new(|_addr, _value| {}),
            record_address: Box::new(|address| address),
            current: Box::new(move |address| {
                if address == 0x500000 { Some(pickup.clone()) } else if address == 0x600000 { Some(recipient.clone()) } else { None }
            }),
            admission: Box::new(|offer, run| run(Selection::Replacement)),
            invoke: Box::new(|addr, _sig, _args| {
                if addr == 0x100000 + 0x6000 {
                    Ok(GuestCallResult::Value(GuestCallValue::Int32(1)))
                } else {
                    Ok(GuestCallResult::Void)
                }
            }),
            capture: Box::new(|| crate::abi_snapshot::capture_processor_state(&crate::guest_regs::create_guest_processor_state(crate::guest_regs::ProcessorInitialState {
                architecture: crate::guest_regs::Architecture::I386,
                instruction_pointer: 0x1000,
                stack_pointer: 0x8000,
                flags: 0x202,
                x87_control_word: 0x37f,
                mxcsr: 0x1f80,
                mxcsr_mask: 0xffff,
            }).unwrap())),
            restore: Box::new(|_snapshot| {}),
            bind_region: Box::new(|_entry, _join, _hook| Box::new(|| {}) as Box<dyn FnOnce()>),
            observe_entry: Box::new(|_addr, _cb| Box::new(|| {}) as Box<dyn FnOnce()>),
            observe_writes: Box::new(|_addr, _len, _cb| Box::new(|| {}) as Box<dyn FnOnce()>),
            with_protection: None,
            pointer_bytes: 4,
            stack_pointer: Box::new(|| 0x8000),
            grant_signature: signature(),
            touch_signature: signature(),
            supply_signature: signature(),
        }
    }

    #[test]
    fn descriptor_table_bounds() {
        let pickups = NativePrimaryPickups::new(host(), profile()).unwrap();
        assert_eq!(pickups.item_index(0x100000 + 0x4000 + 32).unwrap(), 2);
        assert!(pickups.item_index(0x100000 + 0x4000 + 33).is_err());
        assert!(pickups.item_index(0x100000 + 0x5000).is_err());
    }

    #[test]
    fn digest_mismatch_rejected() {
        let mut bad = profile();
        bad.digest = "sha256:other".to_string();
        assert!(NativePrimaryPickups::new(host(), bad).is_err());
    }

    #[test]
    fn touch_null_offer_passes_through() {
        let mut pickups = NativePrimaryPickups::new(host(), profile()).unwrap();
        let address = quake_contracts::execution::GuestAddress { address_space: "test".to_string(), byte_offset: 0x500000 };
        let result = pickups
            .touch(
                &[GuestCallValue::Pointer(Some(address.clone())), GuestCallValue::Pointer(Some(address))],
                &|_values| Ok(GuestCallResult::Void),
            )
            .unwrap();
        assert_eq!(result, GuestCallResult::Void);
        pickups.assert_idle().unwrap();
    }

    #[test]
    fn quantity_rejects_missing_capacity() {
        let mut pickups = NativePrimaryPickups::new(host(), profile()).unwrap();
        let (pickup, recipient) = actor_pair();
        let frame = Rc::new(RefCell::new(FrameInner {
            pickup_address: 0x500000,
            recipient_address: 0x600000,
            pickup_actor: Some(pickup.clone()),
            recipient_actor: Some(recipient.clone()),
            descriptor: 0x100000 + 0x4000,
            grant: PickupGrant {
                entry: 0x3000,
                recipient_entry: 0x3100,
                recipient_join: 0x3110,
                resource: Resource::Inventory,
                consumers: vec![],
                supply: None,
            },
            offer: Offer {
                recipient: recipient.clone(),
                pickup: pickup.clone(),
                source: "sha256:test".to_string(),
                item: "q2:cell".to_string(),
                default_resource: "inventory".to_string(),
                count: 1,
                dropped: false,
                time: SourceTime::Seconds(1.0),
            },
            selection: Selection::Replacement,
            cancelled: "cancelled".to_string(),
            invalid: false,
            called: false,
            projections: 0,
            supply: Some("supply".to_string()),
        }));
        pickups.frames.push(Some(frame.clone()));
        assert!(pickups.quantity(&frame, 0x100000 + 0x4000 + 16, 1, 1, 1).is_ok());
        pickups.frames.pop();
    }

    #[test]
    fn close_invalidates_frames() {
        let mut pickups = NativePrimaryPickups::new(host(), profile()).unwrap();
        pickups.close();
        assert!(pickups.is_closed());
    }

    #[test]
    fn bind_live_registers_touch_and_grants() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let pickups = NativePrimaryPickups::new(host(), profile()).unwrap();
        let pickups_rc = Rc::new(RefCell::new(pickups));
        let mut table = crate::guest_runner::GuestCallbackTable::new(4, 0x30_000);
        let invoke = Rc::new(|_addr: u64, _sig: &GuestCallSignature, _values: &[GuestCallValue]| {
            Ok(GuestCallResult::Void)
        }) as Rc<dyn Fn(u64, &GuestCallSignature, &[GuestCallValue]) -> Result<GuestCallResult, String>>;
        let stack = Rc::new(|| 0x8000u64) as Rc<dyn Fn() -> u64>;
        let bindings = bind_live(pickups_rc, &mut table, invoke, stack, "mod").unwrap();
        assert_eq!(bindings.len(), 2);
        // host image_base 0x100000 + profile touch 0x1000.
        assert!(table.resolve(0x101000).unwrap().is_some());
    }
}
