//! `ResetPermissionless` SOL flows: the whole admin fee goes to the fee collector and the
//! caller is not paid for cranking (it only fronts rent for the next round accounts). Covers
//! both payout branches: nobody on the winning square, and a split-reward win.

mod common;

use common::*;
use godl_api::prelude::*;
use solana_program::pubkey::Pubkey;
use solana_program_test::processor;
use solana_sdk::{
    native_token::LAMPORTS_PER_SOL,
    signature::{Keypair, Signer},
};
use steel::*;

/// Square the crafted rounds win on.
const WINNING_SQUARE: usize = 5;

/// An entropy value whose `Round::rng` lands on `WINNING_SQUARE` with a split reward, so the
/// reset never inspects the top-miner accounts.
fn split_reward_value() -> [u8; 32] {
    let probe = Round::zeroed();
    let rng = (1u64..)
        .find(|r| probe.winning_square(*r) == WINNING_SQUARE && probe.is_split_reward(*r))
        .unwrap();
    let mut value = [0u8; 32];
    value[..8].copy_from_slice(&rng.to_le_bytes());
    value
}

struct Outcome {
    /// Lamports the fee collector gained.
    fee_collected: u64,
    /// Lamports the caller spent (rent for the next round accounts + the transaction fee).
    cranker_paid: u64,
    /// Rent for the `Round` and `PoolRound` accounts the reset opens.
    next_round_rent: u64,
    /// Lamports left in the settled round account above its rent.
    round_remaining: u64,
    config: Config,
    motherlode: SolMotherlode,
    treasury: Treasury,
    round: Round,
}

/// Settle round 1, which holds `deployed` lamports per square, with a permissionless reset
/// signed by a stranger.
async fn reset_round(deployed: &[(usize, u64)], first: u32, refund: bool) -> Outcome {
    let admin = Keypair::new();
    let cranker = Keypair::new();
    let fee_collector = Pubkey::new_unique();
    let var = Pubkey::new_unique();
    let mut config = round_config(admin.pubkey(), var);
    config.fee_collector = fee_collector;
    config.stake_gold_round = first;

    let mut board = Board::zeroed();
    board.round_id = 1;
    board.start_slot = 850;
    board.end_slot = 1000;
    let mut round = Round::zeroed();
    round.id = 1;
    round.expires_at = 1000 + ONE_DAY_SLOTS;
    round.rent_payer = admin.pubkey();
    for (square, amount) in deployed {
        round.deployed[*square] = *amount;
        round.count[*square] = 1;
        round.total_deployed += amount;
    }
    // Exactly rent plus what miners deployed, like a live round account.
    let mut round_account = pod_account(&round);
    let round_rent = solana_sdk::rent::Rent::default().minimum_balance(round_account.data.len());
    round_account.lamports = round_rent + round.total_deployed;

    let mut ctx = EnvBuilder::new(admin.pubkey())
        .fund(cranker.pubkey())
        .account(fee_collector, system_account(LAMPORTS_PER_SOL))
        .account(config_pda().0, pod_account(&config))
        .account(board_pda().0, pod_account(&board))
        .account(round_pda(1).0, round_account)
        .account(
            sol_motherlode_pda().0,
            pod_account(&SolMotherlode::zeroed()),
        )
        .account(RUSH_SOL_VAULT, system_account(LAMPORTS_PER_SOL))
        .account(
            var,
            entropy_var_account(
                board_pda().0,
                if refund {
                    [255; 32]
                } else {
                    split_reward_value()
                },
            ),
        )
        .start_with(|pt| {
            pt.add_builtin_program(
                "mock_entropy",
                entropy_api::ID,
                builtin(processor!(mock_entropy)),
            )
        })
        .await;
    let rent = ctx.banks_client.get_rent().await.unwrap();
    assert_eq!(
        rent.minimum_balance(8 + core::mem::size_of::<Round>()),
        round_rent
    );
    let next_round_rent = round_rent + rent.minimum_balance(8 + core::mem::size_of::<PoolRound>());

    ctx.warp_to_slot(1000 + INTERMISSION_SLOTS).unwrap();
    let fee_before = lamports(&mut ctx, fee_collector).await;
    let cranker_before = lamports(&mut ctx, cranker.pubkey()).await;
    let rush_before = lamports(&mut ctx, RUSH_SOL_VAULT).await;
    let ix = godl_api::sdk::reset_permissionless(
        cranker.pubkey(),
        fee_collector,
        1,
        Pubkey::default(),
        var,
    );
    send(&mut ctx, &[&cranker], &[ix]).await.unwrap();

    let b: Board = get(&mut ctx, board_pda().0).await;
    assert_eq!(b.round_id, 2);
    assert_eq!(lamports(&mut ctx, RUSH_SOL_VAULT).await, rush_before);
    Outcome {
        fee_collected: lamports(&mut ctx, fee_collector).await - fee_before,
        cranker_paid: cranker_before - lamports(&mut ctx, cranker.pubkey()).await,
        next_round_rent,
        round_remaining: lamports(&mut ctx, round_pda(1).0).await - round_rent,
        config: get(&mut ctx, config_pda().0).await,
        motherlode: get(&mut ctx, sol_motherlode_pda().0).await,
        treasury: get(&mut ctx, treasury_pda().0).await,
        round: get(&mut ctx, round_pda(1).0).await,
    }
}

/// The caller fronts the next round's rent and the transaction fee and gets nothing back.
fn assert_cranker_unpaid(o: &Outcome) {
    assert!(
        o.cranker_paid >= o.next_round_rent && o.cranker_paid <= o.next_round_rent + 10_000,
        "cranker paid {}, next round rent {}",
        o.cranker_paid,
        o.next_round_rent
    );
}

/// Nobody deployed on the winning square: everything but the fees is vaulted.
#[tokio::test]
async fn empty_winning_square_pays_the_full_admin_fee_and_no_crank_reward() {
    let total = 10 * LAMPORTS_PER_SOL;
    let o = reset_round(&[(3, total)], 1, false).await;

    let admin_fee = total * ADMIN_FEE_BPS / DENOMINATOR_BPS;
    let motherlode = total * SOL_MOTHERLODE_BPS / DENOMINATOR_BPS;
    assert_eq!(admin_fee, LAMPORTS_PER_SOL / 20);
    assert_eq!(o.fee_collected, admin_fee);
    assert_cranker_unpaid(&o);
    assert_eq!(o.motherlode.amount, 120_000_000);
    assert_eq!(o.config.stake_gold_lamports, 20_000_000);
    assert_eq!(o.motherlode.amount, motherlode);
    assert_eq!(o.round.total_vaulted, total - admin_fee - motherlode);
    assert_eq!(o.treasury.balance, o.round.total_vaulted);
    assert_eq!(o.round_remaining, 0);
}

/// A (split-reward) win: winners keep their stake plus the winnings in the round account.
#[tokio::test]
async fn winning_round_pays_the_full_admin_fee_and_no_crank_reward() {
    let stake = 4 * LAMPORTS_PER_SOL;
    let losers = 6 * LAMPORTS_PER_SOL;
    let total = stake + losers;
    let o = reset_round(&[(WINNING_SQUARE, stake), (3, losers)], 1, false).await;

    let admin_fee = total * ADMIN_FEE_BPS / DENOMINATOR_BPS;
    let motherlode = total * SOL_MOTHERLODE_BPS / DENOMINATOR_BPS;
    assert_eq!(o.fee_collected, admin_fee);
    assert_cranker_unpaid(&o);
    assert_eq!(o.motherlode.amount, 120_000_000);
    assert_eq!(o.config.stake_gold_lamports, 20_000_000);
    assert_eq!(o.motherlode.amount, motherlode);
    assert_eq!(o.round.top_miner, SPLIT_ADDRESS);
    let pot = losers - losers * (ADMIN_FEE_BPS + SOL_MOTHERLODE_BPS) / DENOMINATOR_BPS;
    assert_eq!(o.round.total_vaulted, pot / 10);
    assert_eq!(o.round.total_winnings, pot - pot / 10);
    assert_eq!(o.treasury.balance, o.round.total_vaulted);
    assert_eq!(
        o.round_remaining,
        total - admin_fee - motherlode - o.round.total_vaulted
    );
}

#[tokio::test]
async fn unscheduled_and_earlier_rounds_keep_the_old_fee() {
    for first in [0, 2] {
        let o = reset_round(&[(3, LAMPORTS_PER_SOL)], first, false).await;
        assert_eq!(o.motherlode.amount, 10_000_000);
        assert_eq!(o.config.stake_gold_lamports, 0);
    }
}

#[tokio::test]
async fn refunds_fund_neither_gold_pool() {
    let o = reset_round(&[(3, LAMPORTS_PER_SOL)], 1, true).await;
    assert_eq!(o.motherlode.amount, 0);
    assert_eq!(o.config.stake_gold_lamports, 0);
    assert_eq!(o.round_remaining, LAMPORTS_PER_SOL);
    assert_eq!(o.fee_collected, 0);
}

/// Settle round 1 with one small deployment per entry of `winners` on the winning square,
/// then checkpoint every winner. Returns how many were paid and the lamports the round
/// keeps above rent afterwards.
async fn settle_small_winners(first: u32, winners: &[u64], losing: u64) -> (usize, u64) {
    let admin = Keypair::new();
    let cranker = Keypair::new();
    let fee_collector = Pubkey::new_unique();
    let var = Pubkey::new_unique();
    let mut config = round_config(admin.pubkey(), var);
    config.fee_collector = fee_collector;
    config.stake_gold_round = first;
    let mut vault = GoldVault::zeroed();
    vault.stake_gold_round = first;

    let mut board = Board::zeroed();
    board.round_id = 1;
    board.start_slot = 850;
    board.end_slot = 1000;
    let mut round = Round::zeroed();
    round.id = 1;
    round.expires_at = 1000 + ONE_DAY_SLOTS;
    round.rent_payer = admin.pubkey();
    if losing > 0 {
        round.deployed[0] = losing;
        round.count[0] = 1;
    }
    let authorities: Vec<Pubkey> = winners.iter().map(|_| Pubkey::new_unique()).collect();
    let mut env = EnvBuilder::new(admin.pubkey()).fund(cranker.pubkey());
    let mut cumulative = 0;
    for (authority, amount) in authorities.iter().zip(winners) {
        let mut miner = Miner::zeroed();
        miner.authority = *authority;
        miner.round_id = 1;
        miner.deployed[WINNING_SQUARE] = *amount;
        miner.cumulative[WINNING_SQUARE] = cumulative;
        miner.checkpoint_fee = CHECKPOINT_FEE;
        cumulative += amount;
        env = env.account(miner_pda(*authority).0, pod_account(&miner));
    }
    round.deployed[WINNING_SQUARE] = cumulative;
    round.count[WINNING_SQUARE] = winners.len() as u64;
    round.total_deployed = cumulative + losing;
    let mut round_account = pod_account(&round);
    let round_rent = solana_sdk::rent::Rent::default().minimum_balance(round_account.data.len());
    round_account.lamports = round_rent + round.total_deployed;

    let mut ctx = env
        .account(fee_collector, system_account(LAMPORTS_PER_SOL))
        .account(config_pda().0, pod_account(&config))
        .account(gold_vault_pda().0, pod_account(&vault))
        .account(board_pda().0, pod_account(&board))
        .account(round_pda(1).0, round_account)
        .account(
            sol_motherlode_pda().0,
            pod_account(&SolMotherlode::zeroed()),
        )
        .account(RUSH_SOL_VAULT, system_account(LAMPORTS_PER_SOL))
        .account(
            var,
            entropy_var_account(board_pda().0, split_reward_value()),
        )
        .start_with(|pt| {
            pt.add_builtin_program(
                "mock_entropy",
                entropy_api::ID,
                builtin(processor!(mock_entropy)),
            )
        })
        .await;
    ctx.warp_to_slot(1000 + INTERMISSION_SLOTS).unwrap();
    let reset = godl_api::sdk::reset_permissionless(
        cranker.pubkey(),
        fee_collector,
        1,
        Pubkey::default(),
        var,
    );
    send(&mut ctx, &[&cranker], &[reset]).await.unwrap();

    let mut paid = 0;
    for authority in &authorities {
        let ix = godl_api::sdk::checkpoint_with_miner_extended(cranker.pubkey(), *authority, 1);
        if send(&mut ctx, &[&cranker], &[ix]).await.is_ok() {
            let miner: Miner = get(&mut ctx, miner_pda(*authority).0).await;
            assert_eq!(miner.checkpoint_id, 1);
            assert!(miner.rewards_sol > 0);
            paid += 1;
        }
    }
    (paid, lamports(&mut ctx, round_pda(1).0).await - round_rent)
}

/// With the plain rounded-down fee, these 30 winners left the round 13 lamports short of
/// what the reset had taken, and the last checkpoint could not be paid. Spreading the
/// rounding across consecutive deployments covers it at the old rate and the new one.
#[tokio::test]
async fn every_small_winner_is_paid_at_either_rate() {
    let winners = [1_000_033u64; 30];
    for first in [0, 1] {
        for losing in [0, 7 * LAMPORTS_PER_SOL + 77] {
            let (paid, left) = settle_small_winners(first, &winners, losing).await;
            assert_eq!(paid, 30, "first round {first}, losing pot {losing}");
            assert!(left < 30, "{left} lamports left in the round");
        }
    }
}
