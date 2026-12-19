mod common;

use common::*;
use godl_api::prelude::*;
use solana_program::{account_info::AccountInfo, entrypoint::ProgramResult};
use solana_program_test::processor;
use solana_sdk::{
    native_token::LAMPORTS_PER_SOL,
    program_option::COption,
    program_pack::Pack,
    signature::{Keypair, Signer},
};
use steel::*;

// The reset calls the mint program through its ordinary SDK. Use a test mint
// authority and the real token program to check both supply and treasury custody.
fn mint_fixture(_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    let [treasury, authority, mint, destination, token] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    treasury.is_signer()?.has_address(&treasury_pda().0)?;
    let amount = u64::from_le_bytes(data[1..].try_into().unwrap());
    assert_eq!(data, godl_mint_api::sdk::mint_godl(amount).data);
    assert!(amount <= godl_mint_api::consts::MAX_MINT_AMOUNT);
    mint_to_signed(
        mint,
        destination,
        authority,
        token,
        amount,
        &[godl_mint_api::consts::AUTHORITY],
    )
}

#[test]
fn capped_emissions_preserve_the_winning_reward_first() {
    let mut config = Config::zeroed();
    config.godl_per_round = 8 * GODL;
    config.motherlode_denominator = 4;
    assert_eq!(config.round_emissions(0).unwrap(), (8 * GODL, 2 * GODL));
    config.set_round_emissions();
    assert_eq!(config.round_emissions(0).unwrap(), (5 * GODL, 3 * GODL));
    for headroom in [
        0,
        1,
        4 * GODL,
        5 * GODL,
        5 * GODL + 1,
        8 * GODL - 1,
        8 * GODL,
        MAX_SUPPLY,
    ] {
        let (reward, jackpot) = config.round_emissions(MAX_SUPPLY - headroom).unwrap();
        assert_eq!(reward, headroom.min(5 * GODL));
        assert_eq!(reward + jackpot, headroom.min(8 * GODL));
    }
    assert_eq!(config.round_emissions(MAX_SUPPLY + 1).unwrap(), (0, 0));
    config.godl_per_round = 0;
    assert_eq!(config.round_emissions(0).unwrap(), (0, 0));
}

#[tokio::test]
async fn admin_selects_both_amounts_without_changing_gold_or_timing() {
    let admin = Keypair::new();
    let other = Keypair::new();
    let mut config = round_config(admin.pubkey(), Pubkey::new_unique());
    config.godl_per_round = 8 * GODL;
    config.motherlode_denominator = 4;
    config.stake_gold_round = 1_000_000;
    config.stake_gold_lamports = 234;
    config.staged_stake_lamports = 100;
    config.pending_stake_xaut = 67;
    config.round_slots = 300;
    let mut ctx = EnvBuilder::new(admin.pubkey())
        .fund(admin.pubkey())
        .fund(other.pubkey())
        .account(config_pda().0, pod_account(&config))
        .start()
        .await;
    let set = godl_api::sdk::set_round_emissions;
    assert!(send(&mut ctx, &[&other], &[set(other.pubkey())])
        .await
        .is_err());
    assert_eq!(get::<Config>(&mut ctx, config_pda().0).await, config);
    let reward = |n: u64| godl_api::sdk::set_godl_per_round(admin.pubkey(), n * GODL);
    let divisor = |n| godl_api::sdk::set_motherlode_denominator(admin.pubkey(), n);
    // Both old instructions can run together, but 5 / 2 gives 2.5 GODL.
    send(&mut ctx, &[&admin], &[reward(5), divisor(2)])
        .await
        .unwrap();
    config.godl_per_round = 5 * GODL;
    config.motherlode_denominator = 2;
    assert_eq!(get::<Config>(&mut ctx, config_pda().0).await, config);
    assert_eq!(config.round_emissions(0).unwrap(), (5 * GODL, 5 * GODL / 2));
    send(&mut ctx, &[&admin], &[set(admin.pubkey())])
        .await
        .unwrap();
    config.fixed_motherlode_godl = 3;
    assert_eq!(get::<Config>(&mut ctx, config_pda().0).await, config);
    // The existing reward setter leaves the fixed contribution alone.
    send(&mut ctx, &[&admin], &[reward(4)]).await.unwrap();
    config.godl_per_round = 4 * GODL;
    assert_eq!(get::<Config>(&mut ctx, config_pda().0).await, config);
    assert_eq!(config.round_emissions(0).unwrap(), (4 * GODL, 3 * GODL));
    assert!(send(&mut ctx, &[&admin], &[divisor(0)]).await.is_err());
    assert_eq!(get::<Config>(&mut ctx, config_pda().0).await, config);
    send(&mut ctx, &[&admin], &[divisor(4)]).await.unwrap();
    let restored: Config = get(&mut ctx, config_pda().0).await;
    assert_eq!(restored.round_emissions(0).unwrap(), (4 * GODL, GODL));
}

#[derive(Clone, Copy, PartialEq)]
enum Outcome {
    Split,
    Lottery,
    Jackpot,
    Empty,
    Refund,
}

async fn settle(outcome: Outcome, supply: u64, new_rate: bool) -> (Round, u64, u64) {
    let admin = Keypair::new();
    let cranker = Keypair::new();
    let winner = Pubkey::new_unique();
    let var = Pubkey::new_unique();
    let mut config = round_config(admin.pubkey(), var);
    config.godl_per_round = 8 * GODL;
    config.motherlode_denominator = 4;
    config.stake_gold_round = 1;
    let mut board = Board::zeroed();
    board.round_id = 1;
    board.end_slot = 1000;
    let mut round = Round::zeroed();
    round.id = 1;
    round.rent_payer = admin.pubkey();
    let rng = (1u64..)
        .map(u64::reverse_bits)
        .find(|r| {
            round.is_split_reward(*r) == (outcome != Outcome::Lottery)
                && round.did_hit_motherlode(*r) == (outcome == Outcome::Jackpot)
        })
        .unwrap();
    let mut value = [0; 32];
    value[..8].copy_from_slice(&rng.to_le_bytes());
    if outcome == Outcome::Refund {
        value = [255; 32];
    }
    let ws = round.winning_square(rng);
    let square = if outcome == Outcome::Empty {
        (ws + 1) % 25
    } else {
        ws
    };
    round.deployed[square] = LAMPORTS_PER_SOL;
    round.count[square] = 1;
    round.total_deployed = LAMPORTS_PER_SOL;
    let mut miner = Miner::zeroed();
    miner.authority = winner;
    miner.round_id = 1;
    miner.deployed = round.deployed;
    let mut account = pod_account(&round);
    account.lamports += round.total_deployed;
    let mut treasury = Treasury::zeroed();
    treasury.motherlode = 100 * GODL;
    let authority = godl_mint_api::state::authority_pda().0;
    let mut authority_account = pod_account(&godl_mint_api::state::Authority::zeroed());
    authority_account.owner = godl_mint_api::ID;
    let mut mint = mint_account(supply);
    let mut state = spl_token::state::Mint::unpack(&mint.data).unwrap();
    state.mint_authority = COption::Some(authority);
    state.pack_into_slice(&mut mint.data);
    let treasury_tokens = treasury_tokens_address(treasury_pda().0);
    let mut ctx = EnvBuilder::new(admin.pubkey())
        .fund(admin.pubkey())
        .fund(cranker.pubkey())
        .account(config_pda().0, pod_account(&config))
        .account(board_pda().0, pod_account(&board))
        .account(round_pda(1).0, account)
        .account(miner_pda(winner).0, pod_account(&miner))
        .account(MINT_ADDRESS, mint)
        .account(authority, authority_account)
        .account(treasury_pda().0, pod_account(&treasury))
        .account(
            treasury_tokens,
            token_account(&treasury_pda().0, treasury.motherlode),
        )
        .account(var, entropy_var_account(board_pda().0, value))
        .account(RUSH_SOL_VAULT, system_account(LAMPORTS_PER_SOL))
        .account(
            sol_motherlode_pda().0,
            pod_account(&SolMotherlode::zeroed()),
        )
        .start_with(|pt| {
            pt.add_builtin_program(
                "mock_entropy",
                entropy_api::ID,
                builtin(processor!(mock_entropy)),
            );
            pt.add_builtin_program(
                "godl_mint",
                godl_mint_api::ID,
                builtin(processor!(mint_fixture)),
            );
        })
        .await;
    if new_rate {
        send(
            &mut ctx,
            &[&admin],
            &[godl_api::sdk::set_round_emissions(admin.pubkey())],
        )
        .await
        .unwrap();
    }
    ctx.warp_to_slot(1000 + INTERMISSION_SLOTS).unwrap();
    let reset =
        godl_api::sdk::reset_permissionless(cranker.pubkey(), admin.pubkey(), 1, winner, var);
    send(&mut ctx, &[&cranker], &[reset]).await.unwrap();
    let settled: Round = get(&mut ctx, round_pda(1).0).await;
    let after: Treasury = get(&mut ctx, treasury_pda().0).await;
    let mint = ctx
        .banks_client
        .get_account(MINT_ADDRESS)
        .await
        .unwrap()
        .unwrap();
    let minted = spl_token::state::Mint::unpack(&mint.data).unwrap().supply - supply;
    assert_eq!(
        token_balance(&mut ctx, treasury_tokens).await,
        treasury.motherlode + minted
    );
    assert_eq!(
        settled.top_miner_reward + settled.motherlode + after.motherlode,
        treasury.motherlode + minted
    );
    let cfg: Config = get(&mut ctx, config_pda().0).await;
    assert_eq!(
        cfg.stake_gold_lamports,
        if outcome == Outcome::Refund {
            0
        } else {
            2_000_000
        }
    );
    (settled, after.motherlode, minted)
}

#[tokio::test]
async fn normal_and_jackpot_rounds_mint_five_plus_three() {
    for mode in [Outcome::Split, Outcome::Lottery, Outcome::Jackpot] {
        let (round, pool, minted) = settle(mode, 500_000 * GODL, true).await;
        assert_eq!(minted, 8 * GODL);
        assert_eq!(round.top_miner_reward, 5 * GODL);
        assert_eq!(round.top_miner == SPLIT_ADDRESS, mode != Outcome::Lottery);
        if mode == Outcome::Jackpot {
            assert_eq!((round.motherlode, pool), (90 * GODL, 13 * GODL));
        } else {
            assert_eq!((round.motherlode, pool), (0, 103 * GODL));
        }
    }
}

#[tokio::test]
async fn no_winner_refund_and_supply_cap_never_overmint() {
    for mode in [Outcome::Empty, Outcome::Refund] {
        let (round, pool, minted) = settle(mode, 500_000 * GODL, true).await;
        assert_eq!((round.top_miner_reward, pool, minted), (0, 100 * GODL, 0));
    }
    let (round, pool, minted) = settle(Outcome::Split, MAX_SUPPLY - 6 * GODL, true).await;
    assert_eq!(
        (round.top_miner_reward, pool, minted),
        (5 * GODL, 101 * GODL, 6 * GODL)
    );
    let (round, pool, minted) = settle(Outcome::Split, MAX_SUPPLY - 2 * GODL, true).await;
    assert_eq!(
        (round.top_miner_reward, pool, minted),
        (2 * GODL, 100 * GODL, 2 * GODL)
    );
    let (round, pool, minted) = settle(Outcome::Split, 500_000 * GODL, false).await;
    assert_eq!(
        (round.top_miner_reward, pool, minted),
        (8 * GODL, 102 * GODL, 10 * GODL)
    );
}
