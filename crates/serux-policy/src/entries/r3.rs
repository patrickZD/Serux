//! R3: forbidden. Cannot be undone, or changes the device for good. The AI never
//! sends these (RL-02); the person who needs one does it in their own terminal.

use serux_types::risk::Risk;

use super::{always, checks, more_checks};
use crate::table::{Cond, Entry};

const fn never(program: &'static str) -> Entry {
    always(program, Risk::R3)
}

const fn when(program: &'static str, cond: Cond) -> Entry {
    Entry::new(program, &[], cond, Risk::R3)
}

pub(super) const R3: &[Entry] = &[
    // The boot medium and the fuses.
    when("dd", Cond::Sees(checks::dd_to_boot_medium)),
    when("dd", Cond::Sees(checks::dd_to_fuse)),
    never("blkdiscard"),
    when("mkfs", Cond::Sees(checks::mkfs_whole_medium)),
    when("flash_erase", Cond::Sees(checks::flash_erase_boot)),
    // The root file system.
    when("rm", Cond::Sees(checks::rm_root)),
    // Secure boot keys and the TPM.
    when(
        "mokutil",
        Cond::Has(&["--import", "--reset", "--disable-validation"]),
    ),
    never("efi-updatevar"),
    never("tpm2_clear"),
    never("tpm2_changeauth"),
    never("tpm2_evictcontrol"),
    when("tee", Cond::Sees(more_checks::tee_writes_forbidden)),
    when("sgdisk", Cond::Sees(more_checks::sgdisk_wipes_boot_medium)),
];
