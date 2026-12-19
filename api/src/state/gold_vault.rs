use serde::{Deserialize, Serialize};
use steel::*;

use crate::{
    consts::GOLD_FACTOR_SCALE,
    state::{gold_vault_pda, GodlAccount},
};

/// GoldVault is a singleton account which tracks XAUt0 rewards owed to miners and stakers.
///
/// It owns the WSOL and XAUt0 token accounts used by `BuyGold`: SOL accumulated in the sol
/// motherlode is swapped into XAUt0 and the proceeds are distributed using separate
/// cumulative factors for unrefined balances and weighted stake.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable, Serialize, Deserialize)]
pub struct GoldVault {
    /// Cumulative XAUt0 distributed per gram of unrefined GODL, scaled by `GOLD_FACTOR_SCALE`.
    pub xaut_rewards_factor: Numeric,

    /// XAUt0 awaiting a non-empty pool. Config tracks the staker share of this total.
    pub pending_xaut: u64,

    /// Lifetime XAUt0 credited to both reward factors.
    pub total_xaut_distributed: u64,

    /// Lifetime XAUt0 paid out to miners and stakers.
    pub total_xaut_claimed: u64,

    /// Lifetime SOL swapped into XAUt0.
    pub total_sol_swapped: u64,

    /// Cumulative reward per weighted stake unit, in 10^-24 XAUt0 base units.
    pub stake_factor: [u8; 16],
    /// Mirrored here for delayed checkpoints, which do not take Config.
    pub stake_gold_round: u32,
    /// Fraction of a base unit carried to the next split, scaled by 3,000,000,000.
    pub stake_split_carry: u32,
    /// Staker portion of distributed minus claimed. Miner claims cannot spend it.
    pub stake_outstanding: u64,
}

impl GoldVault {
    pub fn pda() -> (Pubkey, u8) {
        gold_vault_pda()
    }

    /// Credits `xaut` (plus the miners' pending amount) to the rewards factor, split across
    /// `total_unclaimed` grams of unrefined GODL. If nothing is unrefined the amount is parked in
    /// `pending_xaut` instead.
    pub fn distribute_miners(
        &mut self,
        xaut: u64,
        total_unclaimed: u64,
        pending_stake: u64,
    ) -> Result<u64, ProgramError> {
        let amount = self
            .pending_xaut
            .checked_sub(pending_stake)
            .and_then(|amount| amount.checked_add(xaut))
            .ok_or(ProgramError::ArithmeticOverflow)?;
        if amount == 0 {
            return Ok(0);
        }
        if total_unclaimed == 0 {
            self.pending_xaut = amount
                .checked_add(pending_stake)
                .ok_or(ProgramError::ArithmeticOverflow)?;
            return Ok(0);
        }
        let scaled = amount
            .checked_mul(GOLD_FACTOR_SCALE)
            .ok_or(ProgramError::ArithmeticOverflow)?;
        self.xaut_rewards_factor += Numeric::from_fraction(scaled, total_unclaimed);
        self.pending_xaut = pending_stake;
        self.total_xaut_distributed = self
            .total_xaut_distributed
            .checked_add(amount)
            .ok_or(ProgramError::ArithmeticOverflow)?;
        Ok(amount)
    }
}

account!(GodlAccount, GoldVault);
