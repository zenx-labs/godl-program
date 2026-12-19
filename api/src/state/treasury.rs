use serde::{Deserialize, Serialize};
use steel::*;

use super::{fee_floor, GodlAccount};
use crate::consts::STAKERS_BPS;

/// Treasury is a singleton account which is the mint authority for the GODL token and the authority of
/// the program's global token account.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable, Serialize, Deserialize)]
pub struct Treasury {
    // The amount of SOL collected for buy-bury operations.
    pub balance: u64,

    /// The amount of GODL in the motherlode rewards pool.
    pub motherlode: u64,

    /// The cumulative GODL distributed to miners, divided by the total unclaimed GODL at the time of distribution.
    pub miner_rewards_factor: Numeric,

    /// The cumulative GODL distributed to stakers, divided by the total stake at the time of distribution.
    pub stake_rewards_factor: Numeric,

    /// Total weighted staking units, including legacy deposits.
    pub total_staked: u64,

    /// The current total amount of unclaimed GODL mining rewards.
    pub total_unclaimed: u64,

    /// The current total amount of refined GODL mining rewards.
    pub total_refined: u64,
}

account!(GodlAccount, Treasury);

impl Treasury {
    /// Both buyback routes share the same allocation. With no stake, the
    /// entire purchase remains available for burning or the warchest.
    pub fn distribute_buyback(&mut self, purchased: u64) -> u64 {
        if self.total_staked == 0 {
            return 0;
        }
        let shared = fee_floor(purchased, STAKERS_BPS);
        if shared != 0 {
            self.stake_rewards_factor += Numeric::from_fraction(shared, self.total_staked);
        }
        shared
    }
}
