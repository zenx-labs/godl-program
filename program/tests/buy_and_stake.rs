mod common;

use common::*;
use godl_api::prelude::*;
use solana_program::{account_info::AccountInfo, entrypoint::ProgramResult, program::invoke};
use solana_program_test::{processor, ProgramTestContext};
use solana_sdk::{
    compute_budget::ComputeBudgetInstruction,
    signature::{Keypair, Signer},
    transaction::Transaction,
};
use spl_associated_token_account::get_associated_token_address as ata;
use steel::*;

const ID: u64 = 47;
const SOL_IN: u64 = 340_000_000;
const BOUGHT: u64 = 66 * GODL;

// Direct RouteV2 fixture. Use real SPL transfers and give the test pool's GODL
// account the stake PDA as transfer authority to avoid emulating a second DEX.
fn jupiter_fixture(_: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    assert_eq!(accounts.len(), 26);
    assert_eq!(data.len(), 39);
    assert_eq!(data[..8], [187, 100, 250, 204, 49, 196, 175, 20]);
    assert_eq!(
        &data[24..],
        &[0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 108, 16, 39, 0, 1]
    );
    let amount = u64::from_le_bytes(data[8..16].try_into().unwrap());
    assert_eq!(*accounts[3].key, SOL_MINT);
    assert_eq!(*accounts[4].key, MINT_ADDRESS);
    assert_eq!(*accounts[10].key, DAMM_V2_PROGRAM);
    assert_eq!(*accounts[12].key, GODL_SOL_POOL);
    assert!(accounts[0].is_signer);
    assert!(accounts
        .iter()
        .filter(|a| a.is_signer)
        .all(|a| a.key == accounts[0].key));
    // Deliberately misfill one input to exercise the outer program's checks.
    let spent = if amount == SOL_IN + 1 { SOL_IN } else { amount };
    // A router that fills correctly but leaves itself an allowance on the stake's vault.
    if amount == SOL_IN + 2 {
        invoke(
            &spl_token::instruction::approve(
                &spl_token::ID,
                accounts[2].key,
                accounts[15].key,
                accounts[0].key,
                &[],
                1,
            )?,
            &[
                accounts[2].clone(),
                accounts[15].clone(),
                accounts[0].clone(),
                accounts[5].clone(),
            ],
        )?;
    }
    for (from, to, qty) in [(1, 16, spent), (15, 2, BOUGHT)] {
        invoke(
            &spl_token::instruction::transfer(
                &spl_token::ID,
                accounts[from].key,
                accounts[to].key,
                accounts[0].key,
                &[],
                qty,
            )?,
            &[
                accounts[from].clone(),
                accounts[to].clone(),
                accounts[0].clone(),
                accounts[5].clone(),
            ],
        )?;
    }
    Ok(())
}

async fn bank(buyer: Pubkey, dust: u64) -> ProgramTestContext {
    let stake = stake_v2_pda(buyer, ID).0;
    let mut env = EnvBuilder::new(Pubkey::new_unique())
        .fund(buyer)
        .token(buyer, 5 * GODL)
        .rewards_factor(Numeric::from_u64(7))
        .account(
            gold_vault_pda().0,
            pod_account(&GoldVault {
                stake_factor: STAKE_FACTOR_SCALE.to_le_bytes(),
                ..GoldVault::zeroed()
            }),
        )
        .account(SOL_MINT, spl_mint(9))
        .account(
            SOL_POOL_VAULT,
            spl_token_account(SOL_MINT, &DAMM_V2_AUTHORITY, 0, true),
        )
        .account(GODL_POOL_VAULT, token_account(&stake, BOUGHT * 2));
    if dust != 0 {
        env = env
            .account(ata(&stake, &MINT_ADDRESS), token_account(&stake, dust))
            .account(
                ata(&stake, &SOL_MINT),
                spl_token_account(SOL_MINT, &stake, 100, true),
            );
    }
    env.start_with(|pt| {
        pt.add_builtin_program(
            "mock_router",
            JUPITER_PROGRAM,
            builtin(processor!(jupiter_fixture)),
        );
        pt.add_builtin_program(
            "mock_market",
            DAMM_V2_PROGRAM,
            builtin(processor!(jupiter_fixture)),
        );
    })
    .await
}

fn purchase(buyer: Pubkey) -> Instruction {
    buy_and_stake(buyer, ID, SOL_IN, BOUGHT, 100)
}

/// The purchase with the compute limit clients send. The cost varies with how many bump
/// attempts the buyer's addresses need, and the 200,000 default is too tight for some.
fn purchase_tx(buyer: Pubkey) -> [Instruction; 2] {
    [
        ComputeBudgetInstruction::set_compute_unit_limit(400_000),
        purchase(buyer),
    ]
}

#[tokio::test]
async fn market_fill_uses_only_the_new_output_and_current_reward_factors() {
    let user = Keypair::new();
    let buyer = user.pubkey();
    let mut ctx = bank(buyer, 11 * GODL).await;
    let address = stake_v2_pda(buyer, ID).0;
    let ix = purchase(buyer);
    let ixs = [
        ComputeBudgetInstruction::set_compute_unit_limit(400_000),
        ix.clone(),
    ];
    let tx = Transaction::new_with_payer(&ixs, Some(&buyer));
    assert!(bincode::serialized_size(&tx).unwrap() <= 1232);
    send(&mut ctx, &[&user], &ixs).await.unwrap();
    let stake: StakeV2 = get(&mut ctx, address).await;
    assert_eq!(
        (stake.id, stake.authority, stake.executor),
        (ID, buyer, buyer)
    );
    assert_eq!(
        (stake.lock_duration, stake.multiplier),
        (90 * ONE_DAY, 10 * SCALE)
    );
    assert_eq!(stake.weight_version, 1);
    assert_eq!(stake.created_at, stake.last_deposit_at);
    assert_eq!(stake.balance, BOUGHT);
    assert_eq!(
        stake.weighted_units().unwrap(),
        BOUGHT / SCALE * 3_162_277_660
    );
    assert_eq!(stake.rewards_factor, Numeric::from_u64(7));
    assert_eq!(stake.rewards, 0);
    assert_eq!(stake.stake_gold_accrued(), 0);
    assert_eq!(stake.buffer[..16], STAKE_FACTOR_SCALE.to_le_bytes());
    assert_eq!(
        token_balance(&mut ctx, ata(&address, &MINT_ADDRESS)).await,
        BOUGHT + 11 * GODL
    );
    assert_eq!(
        token_balance(&mut ctx, ata(&buyer, &MINT_ADDRESS)).await,
        5 * GODL
    );
    assert_eq!(token_balance(&mut ctx, SOL_POOL_VAULT).await, SOL_IN);
    assert!(!account_exists(&mut ctx, ata(&address, &SOL_MINT)).await);
    assert_invariant(&mut ctx, &[address]).await;
    assert_custom_err(
        send(&mut ctx, &[&user], &[ix]).await,
        GodlError::StakeAlreadyExists as u32,
    );
    assert_eq!(token_balance(&mut ctx, SOL_POOL_VAULT).await, SOL_IN);
}

#[tokio::test]
async fn failed_and_partial_fills_rollback_all_balances_and_rent() {
    let user = Keypair::new();
    let buyer = user.pubkey();
    let mut ctx = bank(buyer, 0).await;
    let address = stake_v2_pda(buyer, ID).0;
    for (input, minimum) in [
        (SOL_IN, BOUGHT + 1),
        (SOL_IN + 1, BOUGHT),
        (SOL_IN + 2, BOUGHT),
    ] {
        let before = lamports(&mut ctx, buyer).await;
        let ixs = [
            ComputeBudgetInstruction::set_compute_unit_limit(400_000),
            buy_and_stake(buyer, ID, input, minimum, 100),
        ];
        assert_custom_err(
            send(&mut ctx, &[&user], &ixs).await,
            GodlError::BuyStakeFill as u32,
        );
        assert_eq!(before - lamports(&mut ctx, buyer).await, 5000);
        for key in [
            address,
            ata(&address, &MINT_ADDRESS),
            ata(&address, &SOL_MINT),
        ] {
            assert!(!account_exists(&mut ctx, key).await);
        }
        assert_eq!(token_balance(&mut ctx, SOL_POOL_VAULT).await, 0);
        assert_eq!(token_balance(&mut ctx, GODL_POOL_VAULT).await, BOUGHT * 2);
        assert_invariant(&mut ctx, &[]).await;
    }
}

#[tokio::test]
async fn only_the_pinned_route_and_fresh_buyer_accounts_are_accepted() {
    let user = Keypair::new();
    let buyer = user.pubkey();
    let mut ctx = bank(buyer, 0).await;
    ctx.warp_to_slot(10).unwrap();
    for (amount, min, expiry, err) in [
        (0, 1, 100, GodlError::AmountTooSmall),
        (1, 0, 100, GodlError::AmountTooSmall),
        (1, 1, 9, GodlError::BuyStakeExpired),
    ] {
        assert_custom_err(
            send(
                &mut ctx,
                &[&user],
                &[buy_and_stake(buyer, ID, amount, min, expiry)],
            )
            .await,
            err as u32,
        );
    }
    for idx in [1, 2, 3, 4, 5, 6, 7, 11, 12, 13, 14, 15, 16, 17, 18] {
        let mut ix = purchase(buyer);
        ix.accounts[idx].pubkey = Pubkey::new_unique();
        assert!(
            send(&mut ctx, &[&user], &[ix]).await.is_err(),
            "account {idx}"
        );
    }
    let mut wrong_buyer = purchase(Pubkey::new_unique());
    wrong_buyer.accounts[0].pubkey = buyer;
    assert!(send(&mut ctx, &[&user], &[wrong_buyer]).await.is_err());
    let mut extra = purchase(buyer);
    extra.data.push(1);
    assert!(send(&mut ctx, &[&user], &[extra]).await.is_err());
    assert_invariant(&mut ctx, &[]).await;
    assert_eq!(token_balance(&mut ctx, SOL_POOL_VAULT).await, 0);
}

#[tokio::test]
async fn lock_and_multiplier_are_specific_to_the_purchase() {
    let user = Keypair::new();
    let buyer = user.pubkey();
    let mut ctx = bank(buyer, 0).await;
    send(&mut ctx, &[&user], &purchase_tx(buyer)).await.unwrap();
    let address = stake_v2_pda(buyer, ID).0;
    let other = stake_v2_pda(buyer, ID + 1).0;
    let stake: StakeV2 = get(&mut ctx, address).await;
    send(
        &mut ctx,
        &[&user],
        &[ix_deposit_v2(buyer, ID + 1, GODL, 90 * ONE_DAY)],
    )
    .await
    .unwrap();
    let regular: StakeV2 = get(&mut ctx, other).await;
    assert_eq!(regular.multiplier, 3_342_465_753);
    assert!(!regular.is_buy_and_stake());
    for ix in [
        top_up_stake_v2(buyer, ID, GODL),
        merge_stake_v2(buyer, ID, ID + 1),
        merge_stake_v2(buyer, ID + 1, ID),
    ] {
        assert_custom_err(
            send(&mut ctx, &[&user], &[ix]).await,
            GodlError::BuyStakeRestricted as u32,
        );
    }
    let mut clock: Clock = ctx.banks_client.get_sysvar().await.unwrap();
    clock.unix_timestamp = stake.created_at + 90 * ONE_DAY - 1;
    ctx.set_sysvar(&clock);
    let withdraw = || ix_withdraw_v2(buyer, ID, u64::MAX);
    assert_custom_err(
        send(&mut ctx, &[&user], &[withdraw()]).await,
        GodlError::StakeLocked as u32,
    );
    assert_invariant(&mut ctx, &[address, other]).await;
    clock.unix_timestamp += 1;
    ctx.set_sysvar(&clock);
    send(&mut ctx, &[&user], &[withdraw()]).await.unwrap();
    assert_eq!(
        token_balance(&mut ctx, ata(&buyer, &MINT_ADDRESS)).await,
        4 * GODL + BOUGHT
    );
    assert_invariant(&mut ctx, &[address, other]).await;
}

#[tokio::test]
async fn market_stake_earns_gold_and_godl_and_only_yield_can_compound() {
    let user = Keypair::new();
    let buyer = user.pubkey();
    let mut ctx = bank(buyer, 0).await;
    send(&mut ctx, &[&user], &purchase_tx(buyer)).await.unwrap();
    let address = stake_v2_pda(buyer, ID).0;
    let stake: StakeV2 = get(&mut ctx, address).await;
    let weight = stake.weighted_units().unwrap();
    let mut treasury: Treasury = get(&mut ctx, treasury_pda().0).await;
    treasury.stake_rewards_factor += Numeric::from_u64(1);
    ctx.set_account(&treasury_pda().0, &pod_account(&treasury).into());
    let mut vault: GoldVault = get(&mut ctx, gold_vault_pda().0).await;
    vault.stake_factor = (STAKE_FACTOR_SCALE + STAKE_XAUT_SCALE).to_le_bytes();
    ctx.set_account(&gold_vault_pda().0, &pod_account(&vault).into());
    send(&mut ctx, &[&user], &[compound_yield_v2(buyer, buyer, ID)])
        .await
        .unwrap();
    let after: StakeV2 = get(&mut ctx, address).await;
    assert_eq!(after.stake_gold_accrued(), weight as u128);
    assert_eq!(after.balance, BOUGHT + weight - weight / 100);
    assert_eq!(
        after.balance,
        token_balance(&mut ctx, ata(&address, &MINT_ADDRESS)).await
    );
    assert_eq!(after.rewards, 0);
    assert_eq!(after.created_at, stake.created_at);
    assert!(after.is_buy_and_stake());
    assert_invariant(&mut ctx, &[address]).await;
}
