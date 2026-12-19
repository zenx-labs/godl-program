use super::{Config, GodlAccount, GoldVault, StakeV2};
use crate::consts::*;
use steel::*;

const OVERFLOW: ProgramError = ProgramError::ArithmeticOverflow;
/// Keep fractions when weights change frequently or several positions are claimed together.
pub const STAKE_XAUT_SCALE: u128 = 1_000_000_000_000;
pub const STAKE_FACTOR_SCALE: u128 = STAKE_XAUT_SCALE * STAKE_XAUT_SCALE;
/// Divisible by six so a series of tiny, ordinary 100:20 swaps splits exactly.
const SPLIT_SCALE: u128 = 3_000_000_000;

pub fn stake_gold_pda(authority: Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[STAKE_GOLD, authority.as_ref()], &crate::ID)
}

/// Wallet carry for fractional claims, closed positions and the legacy 1x stake.
/// The PDA seeds identify the authority. Only the owner can initialize or collect it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct StakeGold {
    pub legacy_factor: [u8; 16],
    pub accrued: [u8; 16],
}

account!(GodlAccount, StakeGold);

pub fn motherlode_bps(round: u64, first_round: u32) -> u64 {
    if first_round != 0 && round >= u64::from(first_round) {
        SOL_MOTHERLODE_BPS
    } else {
        MINER_GOLD_BPS
    }
}

pub fn fee_floor(value: u64, bps: u64) -> u64 {
    (value as u128 * bps as u128 / DENOMINATOR_BPS as u128) as u64
}

/// Allocate rounding across consecutive deployments, starting with the losing pot, so
/// the winners' fees always cover what the reset took out, even with many tiny winners.
/// Each winner pays the plain rounded-down fee or one lamport more, at either rate.
pub fn winner_fee(
    amount: u64,
    cumulative: u64,
    losing: u64,
    ml_bps: u64,
) -> Result<u64, ProgramError> {
    let bps = ADMIN_FEE_BPS + ml_bps;
    let start = losing.checked_add(cumulative).ok_or(OVERFLOW)?;
    let end = start.checked_add(amount).ok_or(OVERFLOW)?;
    Ok((fee_floor(end, bps) - fee_floor(start, bps)).max(1))
}

impl Config {
    pub fn accrue_motherlode(&mut self, round: u64, deployed: u64) -> Result<u64, ProgramError> {
        let amount = fee_floor(deployed, motherlode_bps(round, self.stake_gold_round));
        let extra = amount - fee_floor(deployed, MINER_GOLD_BPS);
        self.stake_gold_lamports = self
            .stake_gold_lamports
            .checked_add(extra)
            .ok_or(OVERFLOW)?;
        Ok(amount)
    }

    /// Keep pre-activation SOL miner-only. A partial withdrawal takes a
    /// proportional share, leaving the remainder in the motherlode ledger.
    pub fn stage_gold(&mut self, amount: u64, balance: u64) -> ProgramResult {
        if amount == 0 || amount > balance || self.stake_gold_lamports > balance {
            return Err(ProgramError::InvalidAccountData);
        }
        let stake = (self.stake_gold_lamports as u128 * amount as u128 / balance as u128) as u64;
        self.stake_gold_lamports -= stake;
        self.staged_stake_lamports = self
            .staged_stake_lamports
            .checked_add(stake)
            .ok_or(OVERFLOW)?;
        Ok(())
    }
}

impl GoldVault {
    pub fn distribute_swap(
        &mut self,
        config: &mut Config,
        sol: u64,
        xaut: u64,
        unrefined: u64,
        weight: u64,
    ) -> Result<(u64, u64), ProgramError> {
        if sol == 0
            || config.staged_stake_lamports > sol
            || self.stake_gold_round != config.stake_gold_round
        {
            return Err(ProgramError::InvalidAccountData);
        }
        let numerator = xaut as u128 * config.staged_stake_lamports as u128;
        let fraction =
            (numerator % sol as u128) * SPLIT_SCALE / sol as u128 + self.stake_split_carry as u128;
        let stake = u64::try_from(numerator / sol as u128 + fraction / SPLIT_SCALE)
            .map_err(|_| OVERFLOW)?;
        self.stake_split_carry = (fraction % SPLIT_SCALE) as u32;
        config.staged_stake_lamports = 0;

        let miners = self.distribute_miners(
            xaut.checked_sub(stake).ok_or(OVERFLOW)?,
            unrefined,
            config.pending_stake_xaut,
        )?;
        let to_stake = stake
            .checked_add(config.pending_stake_xaut)
            .ok_or(OVERFLOW)?;
        if weight == 0 {
            self.pending_xaut = self.pending_xaut.checked_add(stake).ok_or(OVERFLOW)?;
            config.pending_stake_xaut = to_stake;
            return Ok((miners, 0));
        }

        let delta = (to_stake as u128)
            .checked_mul(STAKE_FACTOR_SCALE)
            .ok_or(OVERFLOW)?
            / weight as u128;
        self.stake_factor = u128::from_le_bytes(self.stake_factor)
            .checked_add(delta)
            .ok_or(OVERFLOW)?
            .to_le_bytes();
        self.pending_xaut = self
            .pending_xaut
            .checked_sub(config.pending_stake_xaut)
            .ok_or(OVERFLOW)?;
        config.pending_stake_xaut = 0;
        self.stake_outstanding = self
            .stake_outstanding
            .checked_add(to_stake)
            .ok_or(OVERFLOW)?;
        self.total_xaut_distributed = self
            .total_xaut_distributed
            .checked_add(to_stake)
            .ok_or(OVERFLOW)?;
        Ok((miners, to_stake))
    }

    pub fn record_claim(&mut self, amount: u64, staker: bool) -> ProgramResult {
        if staker {
            self.stake_outstanding = self.stake_outstanding.checked_sub(amount).ok_or(OVERFLOW)?;
        }
        let claimed = self
            .total_xaut_claimed
            .checked_add(amount)
            .ok_or(OVERFLOW)?;
        if claimed
            .checked_add(self.stake_outstanding)
            .ok_or(OVERFLOW)?
            > self.total_xaut_distributed
        {
            return Err(ProgramError::InsufficientFunds);
        }
        self.total_xaut_claimed = claimed;
        Ok(())
    }

    /// Return an accrual nobody can claim to the staker pool. Whole base units become
    /// pending again and are shared out by the next swap that finds weight. The fraction
    /// below one base unit stays outstanding.
    pub fn forfeit_stake_gold(
        &mut self,
        config: &mut Config,
        accrued: u128,
    ) -> Result<u64, ProgramError> {
        let amount = u64::try_from(accrued / STAKE_XAUT_SCALE)
            .unwrap_or(u64::MAX)
            .min(self.stake_outstanding);
        self.stake_outstanding -= amount;
        self.total_xaut_distributed = self
            .total_xaut_distributed
            .checked_sub(amount)
            .ok_or(OVERFLOW)?;
        self.pending_xaut = self.pending_xaut.checked_add(amount).ok_or(OVERFLOW)?;
        config.pending_stake_xaut = config
            .pending_stake_xaut
            .checked_add(amount)
            .ok_or(OVERFLOW)?;
        Ok(amount)
    }

    fn earned(&self, last: [u8; 16], weight: u64) -> Result<u128, ProgramError> {
        let delta = u128::from_le_bytes(self.stake_factor)
            .checked_sub(u128::from_le_bytes(last))
            .ok_or(OVERFLOW)?;
        Ok(delta.checked_mul(weight as u128).ok_or(OVERFLOW)? / STAKE_XAUT_SCALE)
    }
}

impl StakeGold {
    pub fn credit(&mut self, amount: u128) -> ProgramResult {
        self.accrued = u128::from_le_bytes(self.accrued)
            .checked_add(amount)
            .ok_or(OVERFLOW)?
            .to_le_bytes();
        Ok(())
    }

    pub fn sync_legacy(&mut self, vault: &GoldVault, balance: u64) -> ProgramResult {
        self.credit(vault.earned(self.legacy_factor, balance)?)?;
        self.legacy_factor = vault.stake_factor;
        Ok(())
    }

    pub fn claim(&mut self) -> Result<u64, ProgramError> {
        let amount = u128::from_le_bytes(self.accrued);
        self.accrued = (amount % STAKE_XAUT_SCALE).to_le_bytes();
        u64::try_from(amount / STAKE_XAUT_SCALE).map_err(|_| OVERFLOW)
    }
}

impl StakeV2 {
    // The existing 30 reserved bytes fit a u128 factor and 112-bit scaled
    // balance. Even u64::MAX base units at 10^12 precision fit into 104 bits.
    //
    // These bytes were reserved before this layout, so nothing is taken from them on
    // trust. An accrual only ever appears together with a nonzero snapshot, so a position
    // that has never settled reads as having earned nothing.
    pub fn stake_gold_accrued(&self) -> u128 {
        if self.buffer[..16] == [0; 16] {
            return 0;
        }
        let mut bytes = [0; 16];
        bytes[..14].copy_from_slice(&self.buffer[16..]);
        u128::from_le_bytes(bytes)
    }

    pub fn add_stake_gold(&mut self, amount: u128) -> ProgramResult {
        let new = self
            .stake_gold_accrued()
            .checked_add(amount)
            .ok_or(OVERFLOW)?;
        if new >> 112 != 0 {
            return Err(OVERFLOW);
        }
        self.buffer[16..].copy_from_slice(&new.to_le_bytes()[..14]);
        Ok(())
    }

    pub fn take_stake_gold(&mut self) -> u128 {
        let earned = self.stake_gold_accrued();
        self.buffer[16..].fill(0);
        earned
    }

    pub fn sync_stake_gold(&mut self, vault: &GoldVault) -> ProgramResult {
        let mut last = [0; 16];
        last.copy_from_slice(&self.buffer[..16]);
        if u128::from_le_bytes(last) > u128::from_le_bytes(vault.stake_factor) {
            // The factor only grows, so no settlement leaves a snapshot ahead of it. Start
            // the position from the current factor with nothing accrued instead of failing,
            // which would block every withdrawal from it.
            self.buffer[16..].fill(0);
            self.buffer[..16].copy_from_slice(&vault.stake_factor);
            return Ok(());
        }
        if last != vault.stake_factor {
            self.add_stake_gold(vault.earned(last, self.weighted_units()?)?)?;
            self.buffer[..16].copy_from_slice(&vault.stake_factor);
        }
        Ok(())
    }
}
