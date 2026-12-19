use serde::{Deserialize, Serialize};
use steel::*;

use crate::{
    consts::{
        INTERMISSION_SLOTS, MAX_SUPPLY, MOTHERLODE_GODL_PER_ROUND, ONE_GODL, ROUND_REWARD,
        ROUND_SLOTS,
    },
    state::config_pda,
};

use super::GodlAccount;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable, Serialize, Deserialize)]
pub struct Config {
    /// The address that can update the config.
    pub admin: Pubkey,

    /// Reward for the winning square, before the supply cap.
    pub godl_per_round: u64,

    /// The adress with authority to call bury.
    pub bury_authority: Pubkey,

    /// The address that receives admin fees.
    pub fee_collector: Pubkey,

    /// The program id for the protocol swaps.
    pub swap_program: Pubkey,

    /// The address of the entropy var account.
    pub var_address: Pubkey,

    /// Legacy divisor, used while the fixed motherlode contribution is unset.
    pub motherlode_denominator: u64,

    /// The number of mining slots in one round (`board.end_slot = start_slot + round_slots`).
    /// Zero means unset and falls back to `ROUND_SLOTS`. Appended after the original layout so
    /// a resized mainnet account keeps every earlier field at its offset.
    pub round_slots: u64,

    /// The number of slots between a round's `end_slot` and the earliest reset. Zero means
    /// unset and falls back to `INTERMISSION_SLOTS`.
    pub intermission_slots: u64,

    /// First round funding weighted stake rewards. Zero until scheduled.
    pub stake_gold_round: u32,
    /// Whole GODL added to the jackpot each eligible round. Zero preserves legacy settings.
    pub fixed_motherlode_godl: u32,
    /// Stakers' portion of the SOL motherlode and of its staged swap input.
    pub stake_gold_lamports: u64,
    pub staged_stake_lamports: u64,
    /// Stakers' portion of the vault's pending XAUt0 when total weight is zero.
    pub pending_stake_xaut: u64,
}

impl Config {
    pub fn pda() -> (Pubkey, u8) {
        config_pda()
    }

    pub fn set_round_emissions(&mut self) {
        self.godl_per_round = ROUND_REWARD;
        self.fixed_motherlode_godl = MOTHERLODE_GODL_PER_ROUND;
    }

    /// Preserve the existing priority at the cap. A zero mining reward pauses all minting.
    pub fn round_emissions(&self, supply: u64) -> Result<(u64, u64), ProgramError> {
        let remaining = MAX_SUPPLY.saturating_sub(supply);
        let reward = self.godl_per_round.min(remaining);
        if reward == 0 || reward == remaining {
            return Ok((reward, 0));
        }
        let contribution = if self.fixed_motherlode_godl == 0 {
            self.godl_per_round
                .checked_div(self.motherlode_denominator)
                .ok_or(ProgramError::InvalidAccountData)?
        } else {
            u64::from(self.fixed_motherlode_godl)
                .checked_mul(ONE_GODL)
                .ok_or(ProgramError::ArithmeticOverflow)?
        };
        Ok((reward, contribution.min(remaining - reward)))
    }

    /// Mining slots per round, falling back to the compile-time default when unset.
    pub fn round_slots(&self) -> u64 {
        if self.round_slots == 0 {
            ROUND_SLOTS
        } else {
            self.round_slots
        }
    }

    /// Intermission slots after `end_slot`, falling back to the compile-time default when unset.
    pub fn intermission_slots(&self) -> u64 {
        if self.intermission_slots == 0 {
            INTERMISSION_SLOTS
        } else {
            self.intermission_slots
        }
    }
}

account!(GodlAccount, Config);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_offsets_are_frozen() {
        // Raw account offsets = struct offsets + 8 (steel discriminant). The pre-timing layout
        // was 176 bytes (184 on chain); the timing fields and buffer are appended, so
        // `UpdateProtocolConfig` can grow a live account in place.
        assert_eq!(core::mem::size_of::<Config>(), 224);
        assert_eq!(core::mem::offset_of!(Config, motherlode_denominator), 168);
        assert_eq!(core::mem::offset_of!(Config, round_slots), 176);
        assert_eq!(core::mem::offset_of!(Config, intermission_slots), 184);
        assert_eq!(core::mem::offset_of!(Config, stake_gold_round), 192);
        assert_eq!(core::mem::offset_of!(Config, fixed_motherlode_godl), 196);
        assert_eq!(core::mem::offset_of!(Config, stake_gold_lamports), 200);
    }

    #[test]
    fn zero_timing_fields_fall_back_to_defaults() {
        let mut c = Config::zeroed();
        assert_eq!(c.round_slots(), ROUND_SLOTS);
        assert_eq!(c.intermission_slots(), INTERMISSION_SLOTS);
        c.round_slots = 300;
        c.intermission_slots = 50;
        assert_eq!(c.round_slots(), 300);
        assert_eq!(c.intermission_slots(), 50);
    }
}
