mod common;
use common::*;
use godl_api::prelude::*;
use solana_program_test::processor;
use solana_sdk::signature::{Keypair, Signer};
use steel::*;

fn new_pools() -> (Config, GoldVault) {
    let mut c = Config::zeroed();
    c.stake_gold_round = 10;
    let mut v = GoldVault::zeroed();
    v.stake_gold_round = 10;
    (c, v)
}

#[test]
fn old_balances_partial_swaps_donations_and_zero_weight_are_separate() {
    let (mut c, mut v) = new_pools();
    assert_eq!(c.accrue_motherlode(9, 12_000).unwrap(), 120);
    assert_eq!(c.accrue_motherlode(10, 10_000).unwrap(), 120);
    assert_eq!(c.stake_gold_lamports, 20);
    c.stage_gold(120, 240).unwrap();
    assert_eq!((c.stake_gold_lamports, c.staged_stake_lamports), (10, 10));
    // 10 staker lamports, 110 miner lamports and 80 donated WSOL.
    assert_eq!(v.distribute_swap(&mut c, 200, 400, 0, 0).unwrap(), (0, 0));
    assert_eq!((v.pending_xaut, c.pending_stake_xaut), (400, 20));
    assert_eq!(
        v.distribute_miners(20, GODL, c.pending_stake_xaut).unwrap(),
        400
    );
    assert_eq!(v.pending_xaut, 20);
    c.stage_gold(120, 120).unwrap();
    assert_eq!(
        v.distribute_swap(&mut c, 120, 240, 0, GODL).unwrap(),
        (0, 40)
    );
    assert_eq!((v.pending_xaut, c.pending_stake_xaut), (220, 0));
    assert_eq!(
        v.distribute_swap(&mut c, 50, 100, GODL, GODL).unwrap(),
        (320, 0)
    );
    assert_eq!(
        (
            v.total_xaut_distributed,
            v.stake_outstanding,
            v.pending_xaut
        ),
        (760, 40, 0)
    );
    assert!(v.record_claim(721, false).is_err());
    assert!(v.record_claim(41, true).is_err());
    v.record_claim(720, false).unwrap();
    v.record_claim(40, true).unwrap();
    assert_eq!(v.total_xaut_claimed, 760);
}

#[test]
fn tiny_swaps_and_positions_retain_fractional_entitlements() {
    let (mut c, mut v) = new_pools();
    let mut wallet = StakeGold::zeroed();
    let mut positions = [StakeV2::zeroed(); 4];
    for s in &mut positions {
        s.balance = GODL;
        s.multiplier = SCALE;
    }
    for i in 1..=600 {
        c.staged_stake_lamports = 1;
        v.distribute_swap(&mut c, 6, 1, GODL, 4 * GODL).unwrap();
        for s in &mut positions {
            s.sync_stake_gold(&v).unwrap();
            wallet.credit(s.take_stake_gold()).unwrap();
        }
        let amount = wallet.claim().unwrap();
        v.record_claim(amount, true).unwrap();
        assert_eq!(v.total_xaut_claimed, i / 6);
    }
    assert_eq!((v.stake_split_carry, v.stake_outstanding), (0, 0));
    assert_eq!(wallet.claim().unwrap(), 0);
}

#[test]
fn randomized_mining_and_gold_accounting_conserves_both_pools() {
    let (mut c, mut v) = new_pools();
    let mut x = 7_581_342_087_441u64;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut sol = 0;
    let mut total_in = 0;
    let mut total_staker_in = 0;
    let mut swapped_staker_sol = 0;
    let mut xaut = 0;
    let mut wallet = StakeGold::zeroed();
    let mut miner_credits = 0;
    let mut stake_credits = 0;
    for round in 1..=100_000 {
        let losers = next() % 10_000_000_000;
        let mut winners = 0;
        let mut fees = 0;
        let bps = motherlode_bps(round, 10);
        for _ in 0..(1 + next() % 15) {
            let stake = 1 + next() % 1_000_000_000;
            fees += winner_fee(stake, winners, losers, bps).unwrap();
            winners += stake;
        }
        let gross = losers + winners;
        let ml = c.accrue_motherlode(round, gross).unwrap();
        assert_eq!(ml, gross * if round < 10 { 100 } else { 120 } / 10_000);
        // Winners' fees plus the losing pot's cover what the reset takes, at either rate.
        assert!(fees + fee_floor(losers, 50 + bps) >= ml + fee_floor(gross, 50));
        total_staker_in += ml - gross / 100;
        sol += ml;
        if round % 7 != 0 {
            continue;
        }
        let amount = 1 + next() % sol;
        c.stage_gold(amount, sol).unwrap();
        swapped_staker_sol += c.staged_stake_lamports;
        sol -= amount;
        total_in += amount;
        assert_eq!(swapped_staker_sol + c.stake_gold_lamports, total_staker_in);
        let paid = 1 + next() % 50_000;
        xaut += paid;
        let weight = if next() % 13 == 0 {
            0
        } else {
            1 + next() % 4_620_000_000_000_000_000
        };
        let unrefined = if next() % 17 == 0 { 0 } else { 10_000 * GODL };
        let (miners, stake) = v
            .distribute_swap(&mut c, amount + next() % 1000, paid, unrefined, weight)
            .unwrap();
        miner_credits += miners;
        stake_credits += stake;
        wallet.sync_legacy(&v, weight).unwrap();
        v.record_claim(wallet.claim().unwrap(), true).unwrap();
        assert_eq!(v.total_xaut_claimed + v.stake_outstanding, stake_credits);
        assert_eq!(v.total_xaut_distributed, miner_credits + stake_credits);
        assert_eq!(v.total_xaut_distributed + v.pending_xaut, xaut);
        assert!(c.pending_stake_xaut <= v.pending_xaut);
    }
    assert!(total_in > 0);
    assert!(v.stake_outstanding <= 1);
}

#[test]
fn layouts_and_checked_arithmetic() {
    assert_eq!(
        (
            Config::SIZE,
            GoldVault::SIZE,
            StakeV2::SIZE,
            StakeGold::SIZE
        ),
        (232, 88, 200, 40)
    );
    assert_eq!(core::mem::offset_of!(GoldVault, stake_factor), 48);
    assert_eq!(core::mem::offset_of!(GoldVault, stake_gold_round), 64);
    assert_eq!(core::mem::offset_of!(GoldVault, stake_outstanding), 72);
    let (mut c, mut v) = new_pools();
    c.stake_gold_lamports = 100;
    assert!(c.stage_gold(1, 99).is_err());
    assert!(c.stage_gold(0, 100).is_err());
    c.staged_stake_lamports = 10;
    assert!(v.distribute_swap(&mut c, 9, 10, 1, 1).is_err());
    v.stake_factor = u128::MAX.to_le_bytes();
    assert!(v.distribute_swap(&mut c, 10, 10, 1, 1).is_err());
    let mut s = StakeV2::zeroed();
    s.buffer[0] = 1;
    assert!(s.add_stake_gold(1u128 << 112).is_err());
    let max = u64::MAX as u128 * STAKE_XAUT_SCALE;
    s.add_stake_gold(max).unwrap();
    assert_eq!(s.take_stake_gold(), max);
}

#[test]
fn reserved_bytes_are_not_trusted_before_the_first_settlement() {
    let factor = 3 * STAKE_FACTOR_SCALE / GODL as u128;
    let mut vault = GoldVault::zeroed();
    let mut position = StakeV2::zeroed();
    position.balance = GODL;
    position.multiplier = SCALE;

    // Leftover bytes where the accrual lives, on a position that never settled.
    position.buffer[16..].fill(0xAB);
    assert_eq!(position.stake_gold_accrued(), 0);
    assert_eq!(position.take_stake_gold(), 0);
    position.buffer[16..].fill(0xAB);
    position.sync_stake_gold(&vault).unwrap();
    assert_eq!(position.stake_gold_accrued(), 0);
    // The first real settlement replaces them with exactly what was earned.
    vault.stake_factor = factor.to_le_bytes();
    position.sync_stake_gold(&vault).unwrap();
    assert_eq!(position.stake_gold_accrued(), 3 * STAKE_XAUT_SCALE);
    assert_eq!(position.buffer[..16], vault.stake_factor);

    // A snapshot ahead of the vault cannot come from a settlement. The position starts
    // over from the current factor and stays usable, before and after the first swap.
    for vault_factor in [0, factor] {
        vault.stake_factor = vault_factor.to_le_bytes();
        let mut stale = position;
        stale.buffer = [0xCD; 30];
        stale.sync_stake_gold(&vault).unwrap();
        assert_eq!(stale.buffer[..16], vault.stake_factor);
        assert_eq!(stale.stake_gold_accrued(), 0);
        vault.stake_factor = (vault_factor + factor).to_le_bytes();
        stale.sync_stake_gold(&vault).unwrap();
        assert_eq!(stale.stake_gold_accrued(), 3 * STAKE_XAUT_SCALE);
    }
}

#[test]
fn forfeited_accrual_returns_to_the_staker_pool() {
    let (mut c, mut v) = new_pools();
    c.staged_stake_lamports = 60;
    assert_eq!(
        v.distribute_swap(&mut c, 60, 100, 0, 4 * GODL).unwrap(),
        (0, 100)
    );
    let mut holder = StakeV2::zeroed();
    holder.balance = 2 * GODL;
    holder.multiplier = SCALE;
    let mut phantom = holder;
    holder.sync_stake_gold(&v).unwrap();
    phantom.sync_stake_gold(&v).unwrap();
    // The phantom's 50 units go back whole. Nothing is lost or created.
    assert_eq!(
        v.forfeit_stake_gold(&mut c, phantom.take_stake_gold())
            .unwrap(),
        50
    );
    let ledgers = |v: &GoldVault, c: &Config| {
        (
            v.stake_outstanding,
            v.total_xaut_distributed,
            v.pending_xaut,
            c.pending_stake_xaut,
        )
    };
    assert_eq!(ledgers(&v, &c), (50, 50, 50, 50));
    // A fraction below one base unit stays outstanding, and an accrual larger than the
    // whole staker ledger cannot push it below zero.
    assert_eq!(
        v.forfeit_stake_gold(&mut c, STAKE_XAUT_SCALE - 1).unwrap(),
        0
    );
    let (mut v2, mut c2) = (v, c);
    assert_eq!(v2.forfeit_stake_gold(&mut c2, u128::MAX).unwrap(), 50);
    assert_eq!(ledgers(&v2, &c2), (0, 0, 100, 100));
    // The next swap that finds weight shares the returned amount with whoever is staked.
    assert_eq!(
        v.distribute_swap(&mut c, 60, 0, 0, 2 * GODL).unwrap(),
        (0, 50)
    );
    holder.sync_stake_gold(&v).unwrap();
    assert_eq!(holder.stake_gold_accrued(), 100 * STAKE_XAUT_SCALE);
    assert_eq!(ledgers(&v, &c), (100, 100, 0, 0));
}

#[tokio::test]
async fn nft_boost_applies_only_between_attach_and_detach() {
    // Stub just the Core transfer. Both changes of weight run in the real program.
    fn mock_core(_id: &Pubkey, _accounts: &[AccountInfo], _data: &[u8]) -> ProgramResult {
        Ok(())
    }
    let user = Keypair::new();
    let owner = user.pubkey();
    let asset = Pubkey::new_unique();
    let stake = stake_v2_pda(owner, 1).0;
    let mut vault = GoldVault::zeroed();
    let delta = 10 * STAKE_FACTOR_SCALE / GODL as u128;
    vault.stake_factor = delta.to_le_bytes();
    let mut ctx = EnvBuilder::new(owner)
        .stake(spec(owner, 1, GODL, SCALE, false, 1))
        .account(gold_vault_pda().0, pod_account(&vault))
        .account(asset, system_account(10_000_000))
        .account(NFT_BOOST_COLLECTION, system_account(10_000_000))
        .start_with(|pt| {
            pt.add_builtin_program(
                "mock_core",
                MPL_CORE_PROGRAM,
                builtin(processor!(mock_core)),
            );
        })
        .await;

    send(
        &mut ctx,
        &[&user],
        &[godl_api::sdk::stake_nft(owner, 1, asset)],
    )
    .await
    .unwrap();
    let boosted: StakeV2 = get(&mut ctx, stake).await;
    assert_eq!(boosted.stake_gold_accrued(), 10 * STAKE_XAUT_SCALE);
    assert_eq!(boosted.weighted_units().unwrap(), 11 * GODL / 10);
    vault.stake_factor = (2 * delta).to_le_bytes();
    ctx.set_account(&gold_vault_pda().0, &pod_account(&vault).into());
    send(
        &mut ctx,
        &[&user],
        &[godl_api::sdk::unstake_nft(owner, 1, asset)],
    )
    .await
    .unwrap();
    let unboosted: StakeV2 = get(&mut ctx, stake).await;
    assert_eq!(unboosted.stake_gold_accrued(), 21 * STAKE_XAUT_SCALE);
    assert_eq!(unboosted.weighted_units().unwrap(), GODL);
    let treasury: Treasury = get(&mut ctx, treasury_pda().0).await;
    assert_eq!(treasury.total_staked, GODL);
}

#[tokio::test]
async fn stake_creation_top_up_migration_merge_and_compounding_settle_old_weights() {
    let user = Keypair::new();
    let u = user.pubkey();
    let mut vault = GoldVault::zeroed();
    vault.stake_factor = (STAKE_FACTOR_SCALE / GODL as u128).to_le_bytes();
    let mut ctx = EnvBuilder::new(u)
        .stake(spec(u, 1, GODL, 4 * SCALE, false, 0))
        .stake(spec(u, 2, GODL, SCALE, false, 1))
        .stake(spec(u, 3, GODL, 4 * SCALE, true, 1).with_rewards(GODL))
        .stake(spec(u, 4, GODL, 4 * SCALE, false, 0))
        .token(u, 10 * GODL)
        .account(gold_vault_pda().0, pod_account(&vault))
        .start()
        .await;
    let mut omitted = ix_deposit_v2(u, 5, GODL, 0);
    omitted.accounts.pop();
    assert!(send(&mut ctx, &[&user], &[omitted]).await.is_err());
    let mut wrong = ix_deposit_v2(u, 5, GODL, 0);
    wrong.accounts.last_mut().unwrap().pubkey = treasury_pda().0;
    assert!(send(&mut ctx, &[&user], &[wrong]).await.is_err());
    send(&mut ctx, &[&user], &[ix_deposit_v2(u, 5, GODL, 0)])
        .await
        .unwrap();
    let new: StakeV2 = get(&mut ctx, stake_v2_pda(u, 5).0).await;
    assert_eq!(new.stake_gold_accrued(), 0);
    assert_eq!(&new.buffer[..16], &vault.stake_factor);
    send(
        &mut ctx,
        &[&user],
        &[godl_api::sdk::top_up_stake_v2(u, 1, GODL)],
    )
    .await
    .unwrap();
    send(
        &mut ctx,
        &[&user],
        &[godl_api::sdk::merge_stake_v2(u, 1, 2)],
    )
    .await
    .unwrap();
    let merged: StakeV2 = get(&mut ctx, stake_v2_pda(u, 1).0).await;
    assert_eq!(merged.stake_gold_accrued(), 5 * STAKE_XAUT_SCALE);
    assert_eq!(merged.balance, 3 * GODL);
    send(
        &mut ctx,
        &[&user],
        &[godl_api::sdk::compound_yield_v2(u, u, 3)],
    )
    .await
    .unwrap();
    let compounded: StakeV2 = get(&mut ctx, stake_v2_pda(u, 3).0).await;
    assert_eq!(compounded.stake_gold_accrued(), 22 * STAKE_XAUT_SCALE / 10);
    send(
        &mut ctx,
        &[&user],
        &[godl_api::sdk::migrate_stake_weight(u, stake_v2_pda(u, 4).0)],
    )
    .await
    .unwrap();
    let migrated: StakeV2 = get(&mut ctx, stake_v2_pda(u, 4).0).await;
    assert_eq!(migrated.stake_gold_accrued(), 4 * STAKE_XAUT_SCALE);
    vault.stake_factor = (2 * STAKE_FACTOR_SCALE / GODL as u128).to_le_bytes();
    ctx.set_account(&gold_vault_pda().0, &pod_account(&vault).into());
    // The top-up and the merge restarted the minimum hold.
    let mut clock: Clock = ctx.banks_client.get_sysvar().await.unwrap();
    clock.unix_timestamp += MIN_STAKE_HOLD;
    ctx.set_sysvar(&clock);
    send(&mut ctx, &[&user], &[ix_withdraw_v2(u, 1, GODL)])
        .await
        .unwrap();
    let remaining: StakeV2 = get(&mut ctx, stake_v2_pda(u, 1).0).await;
    assert_eq!(remaining.stake_gold_accrued(), 8 * STAKE_XAUT_SCALE);
    assert_eq!(remaining.balance, 2 * GODL);
}
