//! Smoke tests for the SOL-motherlode -> XAUt0 gold rewards flow.
//!
//! Covers: pro-rata distribution by unrefined GODL, lazy/late `MinerExtended`
//! creation, the gold sync at the mutation sites (inject, claim GODL,
//! checkpoint), pending XAUt0 when nothing is unrefined, the legacy
//! checkpoint / deploy expiry and distribution lock, `DeployWithMinerExtended`
//! creating the extended account, and `PreBuyGold` + `BuyGold` end-to-end
//! against a mock swap program.

mod common;

use common::*;
use godl_api::prelude::*;
use solana_program::{
    account_info::AccountInfo,
    entrypoint::ProgramResult,
    program::{invoke, invoke_signed},
    program_error::ProgramError,
};
use solana_program_test::{processor, ProgramTestContext};
use solana_sdk::{
    instruction::AccountMeta,
    native_token::LAMPORTS_PER_SOL,
    program_pack::Pack,
    pubkey::Pubkey,
    signature::{Keypair, Signer},
};
use spl_associated_token_account::get_associated_token_address;
use steel::*;

/// 1 XAUt0 in base units.
const XAUT: u64 = 1_000_000;

const MOCK_SWAP_ID: Pubkey = Pubkey::new_from_array([7u8; 32]);

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn xaut_ata(owner: &Pubkey) -> Pubkey {
    get_associated_token_address(owner, &XAUT_MINT)
}

fn miner_state(authority: Pubkey, unrefined: u64) -> Miner {
    let mut m = Miner::zeroed();
    m.authority = authority;
    m.rewards_godl = unrefined;
    m.lifetime_rewards_godl = unrefined;
    m
}

/// A resolved round 1 (rng = 1 -> winning square 1, split GODL reward) plus a
/// board already on round 2, and a miner that deployed 1 SOL on `square`.
fn resolved_round(admin: &Pubkey) -> (Round, Board) {
    let mut round = Round::zeroed();
    round.id = 1;
    round.slot_hash[0] = 1;
    round.deployed[1] = LAMPORTS_PER_SOL;
    round.count[1] = 1;
    round.total_deployed = LAMPORTS_PER_SOL;
    round.expires_at = 10_000_000_000;
    round.rent_payer = *admin;
    round.top_miner = SPLIT_ADDRESS;
    round.top_miner_reward = 10 * GODL;
    assert_eq!(round.winning_square(round.rng().unwrap()), 1);
    let mut board = Board::zeroed();
    board.round_id = 2;
    (round, board)
}

fn round_miner(authority: Pubkey, square: usize) -> Miner {
    let mut m = miner_state(authority, 0);
    m.round_id = 1;
    m.deployed[square] = LAMPORTS_PER_SOL;
    m.checkpoint_fee = CHECKPOINT_FEE;
    m
}

fn pool_authority() -> (Pubkey, u8) {
    Pubkey::find_program_address(&[b"pool"], &MOCK_SWAP_ID)
}

/// Swap the taker's WSOL for the specified XAUt0 or GODL output.
fn mock_swap(_program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    // Trailing accounts (the swap program's own account, like Jupiter's `program`) are ignored.
    let [taker, taker_sol, taker_xaut, pool_sol, pool_xaut, pool_auth, token_program, ..] =
        accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    let xaut_out = u64::from_le_bytes(data[..8].try_into().unwrap());
    let sol_in = spl_token::state::Account::unpack(&taker_sol.data.borrow())?.amount;
    invoke(
        &spl_token::instruction::transfer(
            token_program.key,
            taker_sol.key,
            pool_sol.key,
            taker.key,
            &[],
            sol_in,
        )?,
        &[
            taker_sol.clone(),
            pool_sol.clone(),
            taker.clone(),
            token_program.clone(),
        ],
    )?;
    let (_, bump) = pool_authority();
    invoke_signed(
        &spl_token::instruction::transfer(
            token_program.key,
            pool_xaut.key,
            taker_xaut.key,
            pool_auth.key,
            &[],
            xaut_out,
        )?,
        &[
            pool_xaut.clone(),
            taker_xaut.clone(),
            pool_auth.clone(),
            token_program.clone(),
        ],
        &[&[b"pool", &[bump]]],
    )?;
    Ok(())
}

#[tokio::test]
async fn buybacks_share_ten_percent_by_weight_for_swap_and_manual_routes() {
    let admin = Keypair::new();
    let alice = Keypair::new();
    let bob = Keypair::new();
    let mut config = round_config(admin.pubkey(), Pubkey::new_unique());
    config.swap_program = MOCK_SWAP_ID;
    let treasury = treasury_pda().0;
    let treasury_tokens = treasury_tokens_address(treasury);
    let wsol = get_associated_token_address(&treasury, &SOL_MINT);
    let chest = get_associated_token_address(&CHEST_ADDRESS, &MINT_ADDRESS);
    let pool_sol = Pubkey::new_unique();
    let pool_godl = Pubkey::new_unique();
    let pool = pool_authority().0;
    let purchase = 1_000 * GODL;
    let mut ctx = EnvBuilder::new(admin.pubkey())
        .stake(spec(alice.pubkey(), 1, 3 * GODL, SCALE, false, 1))
        .stake(spec(bob.pubkey(), 1, GODL, 4 * SCALE, false, 1))
        .account(config_pda().0, pod_account(&config))
        .account(SOL_MINT, spl_mint(9))
        .account(chest, token_account(&CHEST_ADDRESS, 0))
        .account(
            wsol,
            spl_token_account(SOL_MINT, &treasury, LAMPORTS_PER_SOL, true),
        )
        .account(pool_sol, spl_token_account(SOL_MINT, &pool, 0, true))
        .account(pool_godl, token_account(&pool, purchase))
        .start_with(|pt| {
            pt.add_builtin_program("mock_swap", MOCK_SWAP_ID, builtin(processor!(mock_swap)));
        })
        .await;
    let swap_accounts = [
        AccountMeta::new(treasury, false),
        AccountMeta::new(wsol, false),
        AccountMeta::new(treasury_tokens, false),
        AccountMeta::new(pool_sol, false),
        AccountMeta::new(pool_godl, false),
        AccountMeta::new_readonly(pool, false),
        AccountMeta::new_readonly(spl_token::ID, false),
        AccountMeta::new_readonly(MOCK_SWAP_ID, false),
    ];
    let before = token_balance(&mut ctx, treasury_tokens).await;
    let swap = godl_api::sdk::bury(
        admin.pubkey(),
        &swap_accounts,
        &purchase.to_le_bytes(),
        true,
    );
    send(&mut ctx, &[&admin], &[swap]).await.unwrap();
    assert_eq!(token_balance(&mut ctx, chest).await, 900 * GODL);
    assert_eq!(
        token_balance(&mut ctx, treasury_tokens).await,
        before + 100 * GODL
    );
    let after_swap: Treasury = get(&mut ctx, treasury).await;
    assert_eq!(after_swap.stake_rewards_factor, Numeric::from_u64(20));
    let manual = godl_api::sdk::bury_tokens(admin.pubkey(), purchase, false);
    send(&mut ctx, &[&admin], &[manual]).await.unwrap();
    let mint = ctx
        .banks_client
        .get_account(MINT_ADDRESS)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        spl_token::state::Mint::unpack(&mint.data).unwrap().supply,
        (2_000_000 - 900) * GODL
    );
    let after_manual: Treasury = get(&mut ctx, treasury).await;
    assert_eq!(after_manual.stake_rewards_factor, Numeric::from_u64(40));
    for (user, amount) in [(&alice, 120 * GODL), (&bob, 80 * GODL)] {
        let claim = ix_claim_yield_v2(user.pubkey(), 1, u64::MAX, true);
        send(&mut ctx, &[user], &[claim]).await.unwrap();
        let ata = get_associated_token_address(&user.pubkey(), &MINT_ADDRESS);
        assert_eq!(token_balance(&mut ctx, ata).await, amount);
    }
    assert_eq!(
        token_balance(&mut ctx, treasury_tokens).await,
        before - purchase
    );
}

#[test]
fn buybacks_round_down_and_leave_the_full_amount_when_no_one_stakes() {
    let mut treasury = Treasury::zeroed();
    assert_eq!(treasury.distribute_buyback(1_000 * GODL), 0);
    assert_eq!(treasury.stake_rewards_factor, Numeric::ZERO);
    treasury.total_staked = GODL;
    for amount in [0, 1, 9, 10, 11, 999 * GODL + 9, MAX_SUPPLY, u64::MAX] {
        assert_eq!(treasury.distribute_buyback(amount), amount / 10);
    }
}

/// Environment with the gold vault initialized, an XAUt0 mint, `admin` holding
/// 100 XAUt0 and 10_000 GODL (for deposits / injects), and the given miners
/// crafted with unrefined GODL balances (treasury.total_unclaimed = their sum).
fn gold_env(admin: &Keypair, miners: &[(Pubkey, u64)]) -> EnvBuilder {
    let gold_vault = gold_vault_pda().0;
    let mut env = EnvBuilder::new(admin.pubkey())
        .token(admin.pubkey(), 10_000 * GODL)
        .total_unclaimed(miners.iter().map(|(_, u)| *u).sum())
        .account(XAUT_MINT, spl_mint(XAUT_DECIMALS))
        .account(gold_vault, pod_account(&GoldVault::zeroed()))
        .account(
            gold_vault_xaut_address(),
            spl_token_account(XAUT_MINT, &gold_vault, 0, false),
        )
        .account(
            xaut_ata(&admin.pubkey()),
            spl_token_account(XAUT_MINT, &admin.pubkey(), 100 * XAUT, false),
        );
    for (authority, unrefined) in miners {
        env = env.fund(*authority).account(
            miner_pda(*authority).0,
            pod_account(&miner_state(*authority, *unrefined)),
        );
    }
    env
}

/// Pins the clock sysvar's unix timestamp (slot and epoch untouched).
async fn set_time(ctx: &mut ProgramTestContext, unix_timestamp: i64) {
    let mut clock: Clock = ctx.banks_client.get_sysvar().await.unwrap();
    clock.unix_timestamp = unix_timestamp;
    ctx.set_sysvar(&clock);
}

/// Gold distributions are locked until the legacy instructions expire; every
/// test that distributes starts at that time.
async fn start_unlocked(env: EnvBuilder) -> ProgramTestContext {
    let mut ctx = env.start().await;
    set_time(&mut ctx, LEGACY_INSTRUCTION_EXPIRY_TS).await;
    ctx
}

async fn claimable_xaut(ctx: &mut ProgramTestContext, who: &Pubkey) -> u64 {
    token_balance(ctx, xaut_ata(who)).await
}

/// The rewards factor is a truncating I80F48 fixed-point, so every accrual
/// event may floor away up to one base unit (1e-6 XAUt0). Dust stays in the
/// vault; it is never over-paid.
fn assert_dust(actual: u64, expected: u64, events: u64) {
    assert!(
        actual <= expected && actual + events >= expected,
        "expected {expected} (minus at most {events} dust), got {actual}"
    );
}

fn ix_create_ext(payer: &Keypair, authority: Pubkey) -> Instruction {
    godl_api::sdk::create_miner_extended(payer.pubkey(), authority)
}

fn ix_deposit(admin: &Keypair, amount: u64) -> Instruction {
    godl_api::sdk::deposit_gold(admin.pubkey(), amount)
}

fn ix_claim_gold(who: &Keypair) -> Instruction {
    godl_api::sdk::claim_gold(who.pubkey())
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[tokio::test]
async fn distributes_pro_rata_to_unrefined_holders() {
    let admin = Keypair::new();
    let a = Keypair::new();
    let b = Keypair::new();
    let mut ctx = start_unlocked(gold_env(
        &admin,
        &[(a.pubkey(), 100 * GODL), (b.pubkey(), 300 * GODL)],
    ))
    .await;

    // Bulk-create both extended accounts in one tx (permissionless, admin pays).
    send(
        &mut ctx,
        &[&admin],
        &[
            ix_create_ext(&admin, a.pubkey()),
            ix_create_ext(&admin, b.pubkey()),
        ],
    )
    .await
    .unwrap();
    // Idempotent re-run is a no-op.
    send(&mut ctx, &[&admin], &[ix_create_ext(&admin, a.pubkey())])
        .await
        .unwrap();

    send(&mut ctx, &[&admin], &[ix_deposit(&admin, XAUT)])
        .await
        .unwrap();
    let vault: GoldVault = get(&mut ctx, gold_vault_pda().0).await;
    assert_eq!(vault.total_xaut_distributed, XAUT);
    assert_eq!(vault.pending_xaut, 0);
    assert!(vault.xaut_rewards_factor > Numeric::ZERO);

    send(&mut ctx, &[&a], &[ix_claim_gold(&a)]).await.unwrap();
    send(&mut ctx, &[&b], &[ix_claim_gold(&b)]).await.unwrap();
    let paid_a = claimable_xaut(&mut ctx, &a.pubkey()).await;
    let paid_b = claimable_xaut(&mut ctx, &b.pubkey()).await;
    assert_dust(paid_a, 250_000, 1);
    assert_dust(paid_b, 750_000, 1);
    assert_eq!(
        token_balance(&mut ctx, gold_vault_xaut_address()).await,
        XAUT - paid_a - paid_b
    );

    let ext_a: MinerExtended = get(&mut ctx, miner_extended_pda(a.pubkey()).0).await;
    assert_eq!(ext_a.authority, a.pubkey());
    assert_eq!(ext_a.xaut_rewards, 0);
    assert_eq!(ext_a.lifetime_xaut, paid_a);
    let vault: GoldVault = get(&mut ctx, gold_vault_pda().0).await;
    assert_eq!(vault.total_xaut_claimed, paid_a + paid_b);

    // A second claim pays nothing more.
    send(&mut ctx, &[&a], &[ix_claim_gold(&a)]).await.unwrap();
    assert_eq!(claimable_xaut(&mut ctx, &a.pubkey()).await, paid_a);
}

#[tokio::test]
async fn late_extended_account_earns_nothing_from_the_past() {
    let admin = Keypair::new();
    let a = Keypair::new();
    let b = Keypair::new();
    let mut ctx = start_unlocked(gold_env(
        &admin,
        &[(a.pubkey(), 100 * GODL), (b.pubkey(), 300 * GODL)],
    ))
    .await;

    send(&mut ctx, &[&admin], &[ix_create_ext(&admin, a.pubkey())])
        .await
        .unwrap();
    send(&mut ctx, &[&admin], &[ix_deposit(&admin, XAUT)])
        .await
        .unwrap();

    // B opts in late through ClaimGold itself (lazy creation) and gets nothing for the past.
    assert!(!account_exists(&mut ctx, miner_extended_pda(b.pubkey()).0).await);
    send(&mut ctx, &[&b], &[ix_claim_gold(&b)]).await.unwrap();
    assert!(account_exists(&mut ctx, miner_extended_pda(b.pubkey()).0).await);
    assert_eq!(claimable_xaut(&mut ctx, &b.pubkey()).await, 0);

    // From now on both share.
    send(&mut ctx, &[&admin], &[ix_deposit(&admin, XAUT)])
        .await
        .unwrap();
    send(&mut ctx, &[&a], &[ix_claim_gold(&a)]).await.unwrap();
    send(&mut ctx, &[&b], &[ix_claim_gold(&b)]).await.unwrap();
    let paid_a = claimable_xaut(&mut ctx, &a.pubkey()).await;
    let paid_b = claimable_xaut(&mut ctx, &b.pubkey()).await;
    assert_dust(paid_a, 500_000, 2);
    assert_dust(paid_b, 750_000, 1);
    // B's share of the first deposit is stranded in the vault, never over-claimed.
    assert_eq!(
        token_balance(&mut ctx, gold_vault_xaut_address()).await,
        2 * XAUT - paid_a - paid_b
    );
}

#[tokio::test]
async fn inject_unrefined_rewards_syncs_gold_before_changing_weight() {
    let admin = Keypair::new();
    let a = Keypair::new();
    let b = Keypair::new();
    let mut ctx = start_unlocked(gold_env(
        &admin,
        &[(a.pubkey(), 100 * GODL), (b.pubkey(), 100 * GODL)],
    ))
    .await;
    send(
        &mut ctx,
        &[&admin],
        &[
            ix_create_ext(&admin, a.pubkey()),
            ix_create_ext(&admin, b.pubkey()),
        ],
    )
    .await
    .unwrap();

    send(&mut ctx, &[&admin], &[ix_deposit(&admin, XAUT)])
        .await
        .unwrap();

    // Inject 200 GODL to A: A now holds 300 of 400.
    send(
        &mut ctx,
        &[&admin],
        &[godl_api::sdk::inject_unrefined_rewards(
            admin.pubkey(),
            a.pubkey(),
            200 * GODL,
        )],
    )
    .await
    .unwrap();
    let treasury: Treasury = get(&mut ctx, treasury_pda().0).await;
    assert_eq!(treasury.total_unclaimed, 400 * GODL);
    let ext_a: MinerExtended = get(&mut ctx, miner_extended_pda(a.pubkey()).0).await;
    assert_dust(ext_a.xaut_rewards, 500_000, 1); // settled at the old weight

    send(&mut ctx, &[&admin], &[ix_deposit(&admin, XAUT)])
        .await
        .unwrap();
    send(&mut ctx, &[&a], &[ix_claim_gold(&a)]).await.unwrap();
    send(&mut ctx, &[&b], &[ix_claim_gold(&b)]).await.unwrap();
    let paid_a = claimable_xaut(&mut ctx, &a.pubkey()).await;
    let paid_b = claimable_xaut(&mut ctx, &b.pubkey()).await;
    assert_dust(paid_a, 1_250_000, 2);
    assert_dust(paid_b, 750_000, 2);
    assert_eq!(
        token_balance(&mut ctx, gold_vault_xaut_address()).await,
        2 * XAUT - paid_a - paid_b
    );
}

#[tokio::test]
async fn claim_godl_settles_gold_then_drops_weight() {
    let admin = Keypair::new();
    let a = Keypair::new();
    let b = Keypair::new();
    let mut ctx = start_unlocked(gold_env(
        &admin,
        &[(a.pubkey(), 100 * GODL), (b.pubkey(), 100 * GODL)],
    ))
    .await;
    send(
        &mut ctx,
        &[&admin],
        &[
            ix_create_ext(&admin, a.pubkey()),
            ix_create_ext(&admin, b.pubkey()),
        ],
    )
    .await
    .unwrap();
    send(&mut ctx, &[&admin], &[ix_deposit(&admin, XAUT)])
        .await
        .unwrap();

    // A claims all its GODL: weight -> 0, but the gold earned so far is settled first.
    send(&mut ctx, &[&a], &[godl_api::sdk::claim_godl(a.pubkey())])
        .await
        .unwrap();
    let miner_a: Miner = get(&mut ctx, miner_pda(a.pubkey()).0).await;
    assert_eq!(miner_a.rewards_godl, 0);
    let treasury: Treasury = get(&mut ctx, treasury_pda().0).await;
    assert_eq!(treasury.total_unclaimed, 100 * GODL);
    let ext_a: MinerExtended = get(&mut ctx, miner_extended_pda(a.pubkey()).0).await;
    assert_dust(ext_a.xaut_rewards, 500_000, 1);

    // Everything from here goes to B.
    send(&mut ctx, &[&admin], &[ix_deposit(&admin, XAUT)])
        .await
        .unwrap();
    send(&mut ctx, &[&a], &[ix_claim_gold(&a)]).await.unwrap();
    send(&mut ctx, &[&b], &[ix_claim_gold(&b)]).await.unwrap();
    assert_dust(claimable_xaut(&mut ctx, &a.pubkey()).await, 500_000, 1);
    assert_dust(claimable_xaut(&mut ctx, &b.pubkey()).await, 1_500_000, 2);
}

#[tokio::test]
async fn miner_without_unrefined_needs_no_extended_account() {
    let admin = Keypair::new();
    let c = Keypair::new();
    let mut ctx = start_unlocked(gold_env(&admin, &[(c.pubkey(), 0)])).await;

    // ClaimGODL with nothing unrefined and no extended account: allowed, creates nothing.
    send(&mut ctx, &[&c], &[godl_api::sdk::claim_godl(c.pubkey())])
        .await
        .unwrap();
    assert!(!account_exists(&mut ctx, miner_extended_pda(c.pubkey()).0).await);

    // A deposit with nothing unrefined is parked, not lost.
    send(&mut ctx, &[&admin], &[ix_deposit(&admin, XAUT)])
        .await
        .unwrap();
    let vault: GoldVault = get(&mut ctx, gold_vault_pda().0).await;
    assert_eq!(vault.pending_xaut, XAUT);
    assert_eq!(vault.xaut_rewards_factor, Numeric::ZERO);

    // Inject creates the extended account for C; the next deposit includes the pending XAUt0.
    send(
        &mut ctx,
        &[&admin],
        &[godl_api::sdk::inject_unrefined_rewards(
            admin.pubkey(),
            c.pubkey(),
            50 * GODL,
        )],
    )
    .await
    .unwrap();
    assert!(account_exists(&mut ctx, miner_extended_pda(c.pubkey()).0).await);
    send(&mut ctx, &[&admin], &[ix_deposit(&admin, XAUT)])
        .await
        .unwrap();
    let vault: GoldVault = get(&mut ctx, gold_vault_pda().0).await;
    assert_eq!(vault.pending_xaut, 0);
    assert_eq!(vault.total_xaut_distributed, 2 * XAUT);
    send(&mut ctx, &[&c], &[ix_claim_gold(&c)]).await.unwrap();
    assert_dust(claimable_xaut(&mut ctx, &c.pubkey()).await, 2 * XAUT, 1);
}

#[tokio::test]
async fn checkpoint_requires_extended_account_only_when_settling() {
    let admin = Keypair::new();
    let winner = Keypair::new();
    let loser = Keypair::new();
    let (mut round, board) = resolved_round(&admin.pubkey());
    round.deployed[0] = LAMPORTS_PER_SOL;
    round.count[0] = 1;
    round.total_deployed = 2 * LAMPORTS_PER_SOL;

    let mut ctx = start_unlocked(
        gold_env(&admin, &[])
            .fund(winner.pubkey())
            .fund(loser.pubkey())
            .account(board_pda().0, pod_account(&board))
            .account(round_pda(1).0, pod_account(&round))
            .account(
                miner_pda(winner.pubkey()).0,
                pod_account(&round_miner(winner.pubkey(), 1)),
            )
            .account(
                miner_pda(loser.pubkey()).0,
                pod_account(&round_miner(loser.pubkey(), 0)),
            ),
    )
    .await;

    send(
        &mut ctx,
        &[&loser],
        &[godl_api::sdk::checkpoint_with_miner_extended(
            loser.pubkey(),
            loser.pubkey(),
            1,
        )],
    )
    .await
    .unwrap();
    assert!(!account_exists(&mut ctx, miner_extended_pda(loser.pubkey()).0).await);
    let m: Miner = get(&mut ctx, miner_pda(loser.pubkey()).0).await;
    assert_eq!(m.checkpoint_id, 1);
    assert_eq!(m.rewards_godl, 0);

    // The winner is about to be credited GODL, so its extended account must already exist;
    // checkpoint never creates it.
    let winner_ckpt =
        || godl_api::sdk::checkpoint_with_miner_extended(winner.pubkey(), winner.pubkey(), 1);
    assert_custom_err(
        send(&mut ctx, &[&winner], &[winner_ckpt()]).await,
        GodlError::MinerExtendedMissing as u32,
    );
    let m: Miner = get(&mut ctx, miner_pda(winner.pubkey()).0).await;
    assert_eq!(m.checkpoint_id, 0, "rejected before touching the miner");

    // Client creates it first (frontend / bot), then checkpoints.
    send(
        &mut ctx,
        &[&winner],
        &[ix_create_ext(&winner, winner.pubkey()), winner_ckpt()],
    )
    .await
    .unwrap();
    assert!(account_exists(&mut ctx, miner_extended_pda(winner.pubkey()).0).await);
    let m: Miner = get(&mut ctx, miner_pda(winner.pubkey()).0).await;
    assert_eq!(m.checkpoint_id, 1);
    assert_eq!(m.rewards_godl, 10 * GODL);
    let treasury: Treasury = get(&mut ctx, treasury_pda().0).await;
    assert_eq!(treasury.total_unclaimed, 10 * GODL);

    // The winner is now the only unrefined holder and receives the whole distribution.
    send(&mut ctx, &[&admin], &[ix_deposit(&admin, XAUT)])
        .await
        .unwrap();
    send(&mut ctx, &[&winner], &[ix_claim_gold(&winner)])
        .await
        .unwrap();
    assert_dust(claimable_xaut(&mut ctx, &winner.pubkey()).await, XAUT, 1);
}

#[tokio::test]
async fn buy_gold_swaps_motherlode_sol_and_distributes() {
    let admin = Keypair::new();
    let a = Keypair::new();
    let gold_vault = gold_vault_pda().0;
    let (pool_auth, _) = pool_authority();
    let pool_sol = Pubkey::new_unique();
    let pool_xaut = Pubkey::new_unique();

    let mut config = Config::zeroed();
    config.admin = admin.pubkey();
    config.bury_authority = admin.pubkey();
    config.fee_collector = admin.pubkey();
    config.swap_program = MOCK_SWAP_ID;

    let mut motherlode = SolMotherlode::zeroed();
    motherlode.amount = 5 * LAMPORTS_PER_SOL;

    let mut ctx = gold_env(&admin, &[(a.pubkey(), 100 * GODL)])
        .account(config_pda().0, pod_account(&config))
        .account(sol_motherlode_pda().0, pod_account(&motherlode))
        .account(SOL_MINT, spl_mint(9))
        .account(
            gold_vault_sol_address(),
            spl_token_account(SOL_MINT, &gold_vault, 0, true),
        )
        .account(pool_sol, spl_token_account(SOL_MINT, &pool_auth, 0, true))
        .account(
            pool_xaut,
            spl_token_account(XAUT_MINT, &pool_auth, 10 * XAUT, false),
        )
        .start_with(|pt| {
            pt.add_builtin_program("mock_swap", MOCK_SWAP_ID, builtin(processor!(mock_swap)))
        })
        .await;

    let swap_accounts = vec![
        AccountMeta::new(gold_vault, false),
        AccountMeta::new(gold_vault_sol_address(), false),
        AccountMeta::new(gold_vault_xaut_address(), false),
        AccountMeta::new(pool_sol, false),
        AccountMeta::new(pool_xaut, false),
        AccountMeta::new_readonly(pool_auth, false),
        AccountMeta::new_readonly(spl_token::ID, false),
        // The callee program must be in the instruction's account list for the CPI (Jupiter
        // routes include their own program account the same way).
        AccountMeta::new_readonly(MOCK_SWAP_ID, false),
    ];
    let swap_data = XAUT.to_le_bytes();
    // `PreBuyGold` + `BuyGold` in one transaction, like `pre_bury` + `bury`.
    let buy = |amount: u64, min_out: u64| {
        vec![
            godl_api::sdk::pre_buy_gold(admin.pubkey(), amount),
            godl_api::sdk::buy_gold(admin.pubkey(), min_out, &swap_accounts, &swap_data),
        ]
    };

    // Locked while the legacy instructions are still alive.
    set_time(&mut ctx, LEGACY_INSTRUCTION_EXPIRY_TS - 1).await;
    assert_custom_err(
        send(&mut ctx, &[&admin], &buy(LAMPORTS_PER_SOL, 0)).await,
        GodlError::GoldDistributionLocked as u32,
    );
    set_time(&mut ctx, LEGACY_INSTRUCTION_EXPIRY_TS).await;
    send(&mut ctx, &[&admin], &[ix_create_ext(&admin, a.pubkey())])
        .await
        .unwrap();
    let motherlode_lamports_before = lamports(&mut ctx, sol_motherlode_pda().0).await;

    // Over-spending the motherlode ledger is rejected.
    assert_custom_err(
        send(&mut ctx, &[&admin], &buy(6 * LAMPORTS_PER_SOL, 0)).await,
        GodlError::InsufficientMotherlodeBalance as u32,
    );

    // Slippage guard: the mock pays 1 XAUt0, we demand 2. The whole pair rolls back.
    assert_custom_err(
        send(&mut ctx, &[&admin], &buy(2 * LAMPORTS_PER_SOL, 2 * XAUT)).await,
        GodlError::GoldSlippageExceeded as u32,
    );
    let m: SolMotherlode = get(&mut ctx, sol_motherlode_pda().0).await;
    assert_eq!(m.amount, 5 * LAMPORTS_PER_SOL, "failed swap rolled back");
    assert_eq!(
        lamports(&mut ctx, sol_motherlode_pda().0).await,
        motherlode_lamports_before
    );

    // Only the bury authority may call either half.
    assert!(send(
        &mut ctx,
        &[&a],
        &[godl_api::sdk::pre_buy_gold(a.pubkey(), LAMPORTS_PER_SOL)],
    )
    .await
    .is_err());
    assert!(send(
        &mut ctx,
        &[&a],
        &[godl_api::sdk::buy_gold(
            a.pubkey(),
            0,
            &swap_accounts,
            &swap_data
        )],
    )
    .await
    .is_err());

    // BuyGold alone with an empty WSOL account has nothing to swap.
    assert!(send(
        &mut ctx,
        &[&admin],
        &[godl_api::sdk::buy_gold(
            admin.pubkey(),
            0,
            &swap_accounts,
            &swap_data
        )],
    )
    .await
    .is_err());

    send(&mut ctx, &[&admin], &buy(2 * LAMPORTS_PER_SOL, XAUT))
        .await
        .unwrap();

    // All 2 SOL that left the motherlode were swapped: nothing is skimmed on the way.
    let m: SolMotherlode = get(&mut ctx, sol_motherlode_pda().0).await;
    assert_eq!(m.amount, 3 * LAMPORTS_PER_SOL);
    assert_eq!(
        lamports(&mut ctx, sol_motherlode_pda().0).await,
        motherlode_lamports_before - 2 * LAMPORTS_PER_SOL
    );
    assert_eq!(lamports(&mut ctx, RUSH_SOL_VAULT).await, 0);
    assert_eq!(token_balance(&mut ctx, gold_vault_sol_address()).await, 0);
    assert_eq!(
        token_balance(&mut ctx, pool_sol).await,
        2 * LAMPORTS_PER_SOL
    );
    assert_eq!(
        token_balance(&mut ctx, gold_vault_xaut_address()).await,
        XAUT
    );
    let vault: GoldVault = get(&mut ctx, gold_vault).await;
    assert_eq!(vault.total_sol_swapped, 2 * LAMPORTS_PER_SOL);
    assert_eq!(vault.total_xaut_distributed, XAUT);

    send(&mut ctx, &[&a], &[ix_claim_gold(&a)]).await.unwrap();
    assert_dust(claimable_xaut(&mut ctx, &a.pubkey()).await, XAUT, 1);
}

#[tokio::test]
async fn rebase_total_unclaimed_is_a_compare_and_swap() {
    let admin = Keypair::new();
    let a = Keypair::new();
    let mut ctx = start_unlocked(gold_env(&admin, &[(a.pubkey(), 100 * GODL)])).await;

    assert_custom_err(
        send(
            &mut ctx,
            &[&admin],
            &[godl_api::sdk::rebase_total_unclaimed(
                admin.pubkey(),
                99 * GODL,
                100 * GODL,
            )],
        )
        .await,
        GodlError::RebaseMismatch as u32,
    );
    send(
        &mut ctx,
        &[&admin],
        &[godl_api::sdk::rebase_total_unclaimed(
            admin.pubkey(),
            100 * GODL,
            120 * GODL,
        )],
    )
    .await
    .unwrap();
    let treasury: Treasury = get(&mut ctx, treasury_pda().0).await;
    assert_eq!(treasury.total_unclaimed, 120 * GODL);

    // Non-admin is rejected.
    assert_custom_err(
        send(
            &mut ctx,
            &[&a],
            &[godl_api::sdk::rebase_total_unclaimed(
                a.pubkey(),
                120 * GODL,
                100 * GODL,
            )],
        )
        .await,
        GodlError::NotAuthorized as u32,
    );
}

/// The legacy `Checkpoint` layout keeps working for un-migrated clients until the expiry
/// time: it credits GODL exactly as before and never touches gold accounts. Distributions are
/// locked for as long as it is alive, so the bulk creation with factor 0 keeps miners whole.
#[tokio::test]
async fn legacy_checkpoint_layout_works_until_expiry_and_locks_distribution() {
    let admin = Keypair::new();
    let winner = Keypair::new();
    let (round, board) = resolved_round(&admin.pubkey());

    let mut ctx = gold_env(&admin, &[])
        .fund(winner.pubkey())
        .account(board_pda().0, pod_account(&board))
        .account(round_pda(1).0, pod_account(&round))
        .account(
            miner_pda(winner.pubkey()).0,
            pod_account(&round_miner(winner.pubkey(), 1)),
        )
        .start()
        .await;
    set_time(&mut ctx, LEGACY_INSTRUCTION_EXPIRY_TS - 1).await;

    // Eight-account legacy layout.
    let ix = godl_api::sdk::checkpoint(winner.pubkey(), winner.pubkey(), 1);
    assert_eq!(ix.accounts.len(), 8);
    send(&mut ctx, &[&winner], &[ix]).await.unwrap();
    let m: Miner = get(&mut ctx, miner_pda(winner.pubkey()).0).await;
    assert_eq!(m.checkpoint_id, 1);
    assert_eq!(m.rewards_godl, 10 * GODL);
    assert!(!account_exists(&mut ctx, miner_extended_pda(winner.pubkey()).0).await);

    // Distribution is locked while the legacy layout is alive.
    assert_custom_err(
        send(&mut ctx, &[&admin], &[ix_deposit(&admin, XAUT)]).await,
        GodlError::GoldDistributionLocked as u32,
    );

    // The bulk job creates the extended account with factor 0; after expiry the miner is whole.
    send(
        &mut ctx,
        &[&admin],
        &[ix_create_ext(&admin, winner.pubkey())],
    )
    .await
    .unwrap();
    set_time(&mut ctx, LEGACY_INSTRUCTION_EXPIRY_TS).await;
    send(&mut ctx, &[&admin], &[ix_deposit(&admin, XAUT)])
        .await
        .unwrap();
    send(&mut ctx, &[&winner], &[ix_claim_gold(&winner)])
        .await
        .unwrap();
    assert_dust(claimable_xaut(&mut ctx, &winner.pubkey()).await, XAUT, 1);
}

/// After the expiry time the legacy layout is rejected and only the gold-aware checkpoint works.
#[tokio::test]
async fn legacy_checkpoint_expires_at_cutoff_time() {
    let admin = Keypair::new();
    let winner = Keypair::new();
    let (round, board) = resolved_round(&admin.pubkey());

    let mut ctx = start_unlocked(
        gold_env(&admin, &[])
            .fund(winner.pubkey())
            .account(board_pda().0, pod_account(&board))
            .account(round_pda(1).0, pod_account(&round))
            .account(
                miner_pda(winner.pubkey()).0,
                pod_account(&round_miner(winner.pubkey(), 1)),
            ),
    )
    .await;

    assert_custom_err(
        send(
            &mut ctx,
            &[&winner],
            &[godl_api::sdk::checkpoint(
                winner.pubkey(),
                winner.pubkey(),
                1,
            )],
        )
        .await,
        GodlError::LegacyCheckpointExpired as u32,
    );
    let m: Miner = get(&mut ctx, miner_pda(winner.pubkey()).0).await;
    assert_eq!(m.checkpoint_id, 0, "rejected before touching the miner");

    send(
        &mut ctx,
        &[&winner],
        &[
            ix_create_ext(&winner, winner.pubkey()),
            godl_api::sdk::checkpoint_with_miner_extended(winner.pubkey(), winner.pubkey(), 1),
        ],
    )
    .await
    .unwrap();
    let m: Miner = get(&mut ctx, miner_pda(winner.pubkey()).0).await;
    assert_eq!(m.checkpoint_id, 1);
    assert_eq!(m.rewards_godl, 10 * GODL);
    assert!(account_exists(&mut ctx, miner_extended_pda(winner.pubkey()).0).await);
}

/// A live round 1 (already started, so deploy does not touch the entropy accounts) with an
/// empty pool round, plus the matching board.
fn live_round() -> (Round, PoolRound, Board) {
    let mut round = Round::zeroed();
    round.id = 1;
    round.expires_at = 10_000_000_000;
    let mut pool_round = PoolRound::zeroed();
    pool_round.id = 1;
    let mut board = Board::zeroed();
    board.round_id = 1;
    board.start_slot = 0;
    board.end_slot = 10_000_000_000;
    (round, pool_round, board)
}

fn ix_deploy_legacy(who: &Keypair) -> Instruction {
    let mut squares = [false; 25];
    squares[3] = true;
    godl_api::sdk::deploy(
        who.pubkey(),
        who.pubkey(),
        Pubkey::new_unique(),
        LAMPORTS_PER_SOL / 10,
        1,
        squares,
        false,
    )
}

fn ix_deploy_gold(who: &Keypair) -> Instruction {
    let mut squares = [false; 25];
    squares[3] = true;
    godl_api::sdk::deploy_with_miner_extended(
        who.pubkey(),
        who.pubkey(),
        Pubkey::new_unique(),
        LAMPORTS_PER_SOL / 10,
        1,
        squares,
        false,
    )
}

/// Legacy `Deploy` works until the cutoff and never touches gold accounts; after the cutoff it
/// is rejected. `DeployWithMinerExtended` creates the extended account next to the miner and
/// leaves an existing one alone.
#[tokio::test]
async fn deploy_with_miner_extended_creates_extended_account_and_legacy_deploy_expires() {
    let admin = Keypair::new();
    let a = Keypair::new();
    let b = Keypair::new();
    let (round, pool_round, board) = live_round();

    let mut ctx = gold_env(&admin, &[])
        .fund(a.pubkey())
        .fund(b.pubkey())
        .account(board_pda().0, pod_account(&board))
        .account(round_pda(1).0, pod_account(&round))
        .account(pool_round_pda(1).0, pod_account(&pool_round))
        .start()
        .await;

    // Legacy deploy before the cutoff: miner created, no extended account.
    set_time(&mut ctx, LEGACY_INSTRUCTION_EXPIRY_TS - 1).await;
    assert_eq!(ix_deploy_legacy(&a).accounts.len(), 12);
    send(&mut ctx, &[&a], &[ix_deploy_legacy(&a)])
        .await
        .unwrap();
    let m: Miner = get(&mut ctx, miner_pda(a.pubkey()).0).await;
    assert_eq!(m.round_id, 1);
    assert_eq!(m.deployed[3], LAMPORTS_PER_SOL / 10);
    assert!(!account_exists(&mut ctx, miner_extended_pda(a.pubkey()).0).await);

    // After the cutoff the legacy layout is rejected before touching anything.
    set_time(&mut ctx, LEGACY_INSTRUCTION_EXPIRY_TS).await;
    assert_custom_err(
        send(&mut ctx, &[&b], &[ix_deploy_legacy(&b)]).await,
        GodlError::LegacyDeployExpired as u32,
    );
    assert!(!account_exists(&mut ctx, miner_pda(b.pubkey()).0).await);

    // The gold-aware deploy creates miner and extended account together.
    assert_eq!(ix_deploy_gold(&b).accounts.len(), 14);
    send(&mut ctx, &[&b], &[ix_deploy_gold(&b)]).await.unwrap();
    let m: Miner = get(&mut ctx, miner_pda(b.pubkey()).0).await;
    assert_eq!(m.round_id, 1);
    assert_eq!(m.deployed[3], LAMPORTS_PER_SOL / 10);
    let ext: MinerExtended = get(&mut ctx, miner_extended_pda(b.pubkey()).0).await;
    assert_eq!(ext.authority, b.pubkey());
    assert_eq!(ext.xaut_rewards, 0);
    let vault: GoldVault = get(&mut ctx, gold_vault_pda().0).await;
    assert_eq!(ext.xaut_rewards_factor, vault.xaut_rewards_factor);

    // Re-deploying in the same round is still rejected as before, and the extended account
    // survives untouched.
    assert_custom_err(
        send(&mut ctx, &[&b], &[ix_deploy_gold(&b)]).await,
        GodlError::AlreadyDeployedThisRound as u32,
    );
    let ext_again: MinerExtended = get(&mut ctx, miner_extended_pda(b.pubkey()).0).await;
    assert_eq!(ext_again, ext);
}

#[tokio::test]
async fn scheduled_reset_swap_weighted_claim_and_exit() {
    let admin = Keypair::new();
    let alice = Keypair::new();
    let bob = Keypair::new();
    let miner = Keypair::new();
    let (a, b, m) = (alice.pubkey(), bob.pubkey(), miner.pubkey());
    let var = Pubkey::new_unique();
    let mut config = round_config(admin.pubkey(), var);
    config.swap_program = MOCK_SWAP_ID;
    let vault = gold_vault_pda().0;
    let (pool_auth, _) = pool_authority();
    let pool_sol = Pubkey::new_unique();
    let pool_xaut = Pubkey::new_unique();
    let mut round = Round::zeroed();
    round.id = 1;
    round.deployed[0] = 100 * LAMPORTS_PER_SOL;
    round.total_deployed = round.deployed[0];
    round.count[0] = 1;
    let mut round_account = pod_account(&round);
    round_account.lamports += round.total_deployed;
    let mut rng = [0; 32];
    rng[0] = 3;
    let mut ctx = gold_env(&admin, &[(m, 100 * GODL)])
        .stake(spec(a, 1, GODL, 4 * SCALE, false, 1))
        .stake(spec(b, 1, GODL, SCALE, true, 1))
        .stake(spec(b, 2, 9 * GODL / 10, SCALE, false, 1))
        .stake_v1(a, GODL, 0)
        .account(config_pda().0, pod_account(&config))
        .account(round_pda(1).0, round_account)
        .account(RUSH_SOL_VAULT, system_account(LAMPORTS_PER_SOL))
        .account(var, entropy_var_account(board_pda().0, rng))
        .account(
            sol_motherlode_pda().0,
            pod_account(&SolMotherlode::zeroed()),
        )
        .account(SOL_MINT, spl_mint(9))
        .account(
            gold_vault_sol_address(),
            spl_token_account(SOL_MINT, &vault, 0, true),
        )
        .account(pool_sol, spl_token_account(SOL_MINT, &pool_auth, 0, true))
        .account(
            pool_xaut,
            spl_token_account(XAUT_MINT, &pool_auth, 10 * XAUT, false),
        )
        .start_with(|pt| {
            pt.add_builtin_program("mock_swap", MOCK_SWAP_ID, builtin(processor!(mock_swap)));
            pt.add_builtin_program(
                "mock_entropy",
                entropy_api::ID,
                builtin(processor!(mock_entropy)),
            );
        })
        .await;
    let schedule = |signer, first| godl_api::sdk::schedule_stake_gold(signer, first);
    set_time(&mut ctx, LEGACY_INSTRUCTION_EXPIRY_TS - 1).await;
    assert!(send(&mut ctx, &[&admin], &[schedule(admin.pubkey(), 1)])
        .await
        .is_err());
    set_time(&mut ctx, LEGACY_INSTRUCTION_EXPIRY_TS).await;
    assert!(send(
        &mut ctx,
        &[&admin],
        &[schedule(admin.pubkey(), u32::MAX as u64 + 1)]
    )
    .await
    .is_err());
    assert!(send(&mut ctx, &[&alice], &[schedule(a, 1)]).await.is_err());
    assert!(send(&mut ctx, &[&admin], &[schedule(admin.pubkey(), 0)])
        .await
        .is_err());
    send(
        &mut ctx,
        &[&admin],
        &[
            godl_api::sdk::set_round_emissions(admin.pubkey()),
            schedule(admin.pubkey(), 1),
            ix_create_ext(&admin, m),
        ],
    )
    .await
    .unwrap();
    // Until the scheduled round opens, the admin can move the schedule or cancel it.
    for first in [7, 0, 1] {
        send(&mut ctx, &[&admin], &[schedule(admin.pubkey(), first)])
            .await
            .unwrap();
        let cfg: Config = get(&mut ctx, config_pda().0).await;
        let state: GoldVault = get(&mut ctx, vault).await;
        assert_eq!(
            (cfg.stake_gold_round, state.stake_gold_round),
            (first as u32, first as u32)
        );
        assert!(send(&mut ctx, &[&alice], &[schedule(a, 3)]).await.is_err());
    }

    let mut board = Board::zeroed();
    board.round_id = 1;
    board.end_slot = 1000;
    ctx.set_account(&board_pda().0, &pod_account(&board).into());
    // Round 1 is open: miners are deploying under the new rate, so it is final.
    for first in [0, 2, 9] {
        assert!(
            send(&mut ctx, &[&admin], &[schedule(admin.pubkey(), first)])
                .await
                .is_err()
        );
    }

    ctx.warp_to_slot(1000 + INTERMISSION_SLOTS).unwrap();
    set_time(&mut ctx, LEGACY_INSTRUCTION_EXPIRY_TS).await;
    let reset = godl_api::sdk::reset_permissionless(a, admin.pubkey(), 1, Pubkey::default(), var);
    send(&mut ctx, &[&alice], &[reset]).await.unwrap();
    let ml: SolMotherlode = get(&mut ctx, sol_motherlode_pda().0).await;
    let cfg: Config = get(&mut ctx, config_pda().0).await;
    assert_eq!(cfg.stake_gold_round, 1);
    assert_eq!(cfg.round_emissions(0).unwrap(), (5 * GODL, 3 * GODL));
    assert_eq!(
        (ml.amount, cfg.stake_gold_lamports),
        (1_200_000_000, 200_000_000)
    );
    let swap_accounts = [
        AccountMeta::new(vault, false),
        AccountMeta::new(gold_vault_sol_address(), false),
        AccountMeta::new(gold_vault_xaut_address(), false),
        AccountMeta::new(pool_sol, false),
        AccountMeta::new(pool_xaut, false),
        AccountMeta::new_readonly(pool_auth, false),
        AccountMeta::new_readonly(spl_token::ID, false),
        AccountMeta::new_readonly(MOCK_SWAP_ID, false),
    ];
    let buy = |min| {
        [
            godl_api::sdk::pre_buy_gold(admin.pubkey(), ml.amount),
            godl_api::sdk::buy_gold(
                admin.pubkey(),
                min,
                &swap_accounts,
                &600_000u64.to_le_bytes(),
            ),
        ]
    };
    assert!(send(&mut ctx, &[&admin], &buy(600_001)).await.is_err());
    let after_fail: Config = get(&mut ctx, config_pda().0).await;
    assert_eq!(cfg, after_fail);
    send(&mut ctx, &[&admin], &buy(600_000)).await.unwrap();
    let state: GoldVault = get(&mut ctx, vault).await;
    assert_eq!(
        (state.total_xaut_distributed, state.stake_outstanding),
        (600_000, 100_000)
    );
    let cfg: Config = get(&mut ctx, config_pda().0).await;
    assert_eq!((cfg.stake_gold_lamports, cfg.staged_stake_lamports), (0, 0));
    send(&mut ctx, &[&miner], &[ix_claim_gold(&miner)])
        .await
        .unwrap();
    assert_dust(claimable_xaut(&mut ctx, &m).await, 500_000, 1);

    let claim_a = || godl_api::sdk::claim_stake_gold(a, true, &[1]);
    let mut other_stake = claim_a();
    other_stake.accounts.last_mut().unwrap().pubkey = stake_v2_pda(b, 1).0;
    let mut wrong_recipient = claim_a();
    wrong_recipient.accounts[4].pubkey = xaut_ata(&m);
    let mut wrong_wallet = claim_a();
    wrong_wallet.accounts[1].pubkey = stake_gold_pda(b).0;
    for ix in [
        other_stake,
        wrong_recipient,
        wrong_wallet,
        godl_api::sdk::claim_stake_gold(a, false, &[1, 1]),
    ] {
        assert!(send(&mut ctx, &[&alice], &[ix]).await.is_err());
    }
    assert!(!account_exists(&mut ctx, stake_gold_pda(a).0).await);
    // Alice exits both stakes before claiming. The wallet carry survives closing.
    send(
        &mut ctx,
        &[&alice],
        &[
            godl_api::sdk::withdraw(a, GODL),
            ix_withdraw_v2(a, 1, GODL),
            godl_api::sdk::close_stake_v2(a, 1),
        ],
    )
    .await
    .unwrap();
    assert!(!account_exists(&mut ctx, stake_v2_pda(a, 1).0).await);
    let claim_closed = || godl_api::sdk::claim_stake_gold(a, false, &[]);
    send(&mut ctx, &[&alice], &[claim_closed()]).await.unwrap();
    send(&mut ctx, &[&alice], &[claim_closed()]).await.unwrap();
    assert_eq!(claimable_xaut(&mut ctx, &a).await, 60_000);
    let claim_b = || godl_api::sdk::claim_stake_gold(b, false, &[1, 2]);
    send(&mut ctx, &[&bob], &[claim_b()]).await.unwrap();
    send(&mut ctx, &[&bob], &[claim_b()]).await.unwrap();
    assert_eq!(claimable_xaut(&mut ctx, &b).await, 40_000);
    let state: GoldVault = get(&mut ctx, vault).await;
    assert_eq!(state.stake_outstanding, 0);
    assert_eq!(
        state.total_xaut_claimed + token_balance(&mut ctx, gold_vault_xaut_address()).await,
        600_000
    );
}

#[tokio::test]
async fn full_stake_gold_batch_creates_wallet_and_recipient_and_preserves_dust() {
    let admin = Keypair::new();
    let user = Keypair::new();
    let owner = user.pubkey();
    let vault = gold_vault_pda().0;
    let mut state = GoldVault::zeroed();
    state.stake_gold_round = 1;
    // Each of nine stakes earns half a base unit. The last half is wallet carry.
    state.stake_factor = (STAKE_FACTOR_SCALE / (2 * GODL as u128)).to_le_bytes();
    state.stake_outstanding = 5;
    state.total_xaut_distributed = 5;
    let ids = [1, 2, 3, 4, 5, 6, 7, 8];
    let mut env = gold_env(&admin, &[])
        .stake_v1(owner, GODL, 0)
        .account(vault, pod_account(&state))
        .account(
            gold_vault_xaut_address(),
            spl_token_account(XAUT_MINT, &vault, 5, false),
        );
    for id in ids {
        env = env.stake(spec(owner, id, GODL, SCALE, false, 1));
    }
    let mut ctx = env.start().await;
    assert!(!account_exists(&mut ctx, xaut_ata(&owner)).await);
    let batch = || godl_api::sdk::claim_stake_gold(owner, true, &ids);
    send(&mut ctx, &[&user], &[batch()]).await.unwrap();
    assert_eq!(claimable_xaut(&mut ctx, &owner).await, 4);
    let wallet: StakeGold = get(&mut ctx, stake_gold_pda(owner).0).await;
    assert_eq!(u128::from_le_bytes(wallet.accrued), STAKE_XAUT_SCALE / 2);
    let state: GoldVault = get(&mut ctx, vault).await;
    assert_eq!((state.stake_outstanding, state.total_xaut_claimed), (1, 4));
    send(&mut ctx, &[&user], &[batch()]).await.unwrap();
    assert_eq!(
        get::<StakeGold>(&mut ctx, stake_gold_pda(owner).0).await,
        wallet
    );
    assert_eq!(token_balance(&mut ctx, gold_vault_xaut_address()).await, 1);
}

#[tokio::test]
async fn late_checkpoint_uses_settlement_round_not_current_round() {
    for (first, net) in [(1, 983_000_000), (2, 985_000_000)] {
        let admin = Keypair::new();
        let winner = Keypair::new();
        let (round, board) = resolved_round(&admin.pubkey());
        let w = winner.pubkey();
        let mut vault = GoldVault::zeroed();
        vault.stake_gold_round = first;
        let mut ctx = start_unlocked(
            gold_env(&admin, &[])
                .fund(w)
                .account(gold_vault_pda().0, pod_account(&vault))
                .account(board_pda().0, pod_account(&board))
                .account(round_pda(1).0, pod_account(&round))
                .account(miner_pda(w).0, pod_account(&round_miner(w, 1))),
        )
        .await;
        send(
            &mut ctx,
            &[&winner],
            &[
                ix_create_ext(&winner, w),
                godl_api::sdk::checkpoint_with_miner_extended(w, w, 1),
            ],
        )
        .await
        .unwrap();
        let miner: Miner = get(&mut ctx, miner_pda(w).0).await;
        assert_eq!(miner.rewards_sol, net);
    }
}
