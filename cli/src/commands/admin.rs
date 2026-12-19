use anyhow::Result;
use solana_client::nonblocking::rpc_client::RpcClient;
use solana_sdk::{keccak, pubkey::Pubkey, signature::Signer};

use godl_api::prelude::*;
use steel::AccountDeserialize;

use crate::transaction::submit_transaction;

/// Set admin authority
pub async fn set_admin(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
) -> Result<()> {
    let ix = godl_api::sdk::set_admin(payer.pubkey(), payer.pubkey());
    submit_transaction(rpc, payer, &[ix]).await?;
    Ok(())
}

/// Set fee collector
pub async fn set_fee_collector(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
    fee_collector: Pubkey,
) -> Result<()> {
    let ix = godl_api::sdk::set_fee_collector(payer.pubkey(), fee_collector);
    submit_transaction(rpc, payer, &[ix]).await?;
    Ok(())
}

/// Set swap program
pub async fn set_swap_program(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
    swap_program: Pubkey,
) -> Result<()> {
    let ix = godl_api::sdk::set_swap_program(payer.pubkey(), swap_program);
    submit_transaction(rpc, payer, &[ix]).await?;
    Ok(())
}

/// Set motherlode denominator
pub async fn set_motherlode_denominator(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
    motherlode_denominator: u64,
) -> Result<()> {
    let config = crate::rpc::get_config(rpc).await?;
    if config.fixed_motherlode_godl != 0 {
        println!(
            "Note: this removes the fixed {} GODL motherlode contribution. Each eligible reset will add godl_per_round / {} instead.",
            config.fixed_motherlode_godl, motherlode_denominator
        );
    }
    let ix = godl_api::sdk::set_motherlode_denominator(payer.pubkey(), motherlode_denominator);
    submit_transaction(rpc, payer, &[ix]).await?;
    Ok(())
}

/// Set GODL per round
pub async fn set_godl_per_round(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
    godl_per_round: u64,
) -> Result<()> {
    let ix = godl_api::sdk::set_godl_per_round(payer.pubkey(), godl_per_round);
    submit_transaction(rpc, payer, &[ix]).await?;
    Ok(())
}

/// Set the round length and intermission in slots (admin only). An omitted value keeps the
/// current on-chain one. A config account still on the pre-timing layout cannot be parsed; it
/// reports the compile-time defaults as current and is grown by the instruction itself.
pub async fn update_protocol_config(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
    round_slots: Option<u64>,
    intermission_slots: Option<u64>,
) -> Result<()> {
    let account = rpc.get_account(&config_pda().0).await?;
    let (current_round_slots, current_intermission_slots) =
        match Config::try_from_bytes(&account.data) {
            Ok(config) => (config.round_slots(), config.intermission_slots()),
            Err(_) => {
                println!(
                    "  config account is on the legacy layout ({} bytes); it will be resized",
                    account.data.len()
                );
                (ROUND_SLOTS, INTERMISSION_SLOTS)
            }
        };
    let new_round_slots = round_slots.unwrap_or(current_round_slots);
    let new_intermission_slots = intermission_slots.unwrap_or(current_intermission_slots);
    println!("Update Protocol Config");
    println!(
        "  round_slots: {} -> {}",
        current_round_slots, new_round_slots
    );
    println!(
        "  intermission_slots: {} -> {}",
        current_intermission_slots, new_intermission_slots
    );
    let ix = godl_api::sdk::update_protocol_config(
        payer.pubkey(),
        new_round_slots,
        new_intermission_slots,
    );
    submit_transaction(rpc, payer, &[ix]).await?;
    Ok(())
}

/// Set VAR address
pub async fn set_var_address(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
    new_var_address: Pubkey,
) -> Result<()> {
    let ix = godl_api::sdk::set_var_address(payer.pubkey(), new_var_address);
    submit_transaction(rpc, payer, &[ix]).await?;
    Ok(())
}

/// Create a new VAR account
pub async fn new_var(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
    provider: Pubkey,
    commit: keccak::Hash,
    samples: u64,
) -> Result<()> {
    use godl_api::state::board_pda;

    let board_address = board_pda().0;
    let var_address = entropy_api::state::var_pda(board_address, 0).0;
    println!("Var address: {}", var_address);
    let ix = godl_api::sdk::new_var(payer.pubkey(), provider, 0, commit.to_bytes(), samples);
    submit_transaction(rpc, payer, &[ix]).await?;
    Ok(())
}

/// Withdraw SOL from the treasury vault
pub async fn withdraw_vault(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
    amount: u64,
) -> Result<()> {
    let ix = godl_api::sdk::withdraw_vault(payer.pubkey(), amount);
    submit_transaction(rpc, payer, &[ix]).await?;
    println!("Withdrew {} lamports from treasury vault", amount);
    Ok(())
}

/// Simulate withdraw SOL from the treasury vault
pub async fn simulate_withdraw_vault(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
    amount: u64,
) -> Result<()> {
    use crate::transaction::simulate_transaction;

    let ix = godl_api::sdk::withdraw_vault(payer.pubkey(), amount);
    println!(
        "Simulating withdrawal of {} lamports from treasury vault",
        amount
    );
    simulate_transaction(rpc, payer, &[ix]).await?;
    Ok(())
}

/// Withdraw the OTC desk's accumulated SOL balance to the chest (permissionless).
pub async fn withdraw_sol_otc(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
) -> Result<()> {
    let ix = godl_api::sdk::withdraw_sol_otc(payer.pubkey());
    submit_transaction(rpc, payer, &[ix]).await?;
    println!("Withdrew OTC treasury SOL balance to chest");
    Ok(())
}

/// Inject GODL into the motherlode rewards pool
pub async fn inject_godl_motherlode(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
    amount: f64,
) -> Result<()> {
    let amount_raw = spl_token::ui_amount_to_amount(amount, godl_api::consts::TOKEN_DECIMALS);
    let ix = godl_api::sdk::inject_godl_motherlode(payer.pubkey(), amount_raw);
    submit_transaction(rpc, payer, &[ix]).await?;
    println!("Injected {} GODL into motherlode", amount);
    Ok(())
}

/// Inject unrefined GODL rewards into a miner account (bury authority only).
pub async fn inject_unrefined_rewards(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
    miner: Pubkey,
    amount: f64,
) -> Result<()> {
    let amount_raw = spl_token::ui_amount_to_amount(amount, godl_api::consts::TOKEN_DECIMALS);
    let ix = godl_api::sdk::inject_unrefined_rewards(payer.pubkey(), miner, amount_raw);
    submit_transaction(rpc, payer, &[ix]).await?;
    println!("Injected {} unrefined GODL into miner {}", amount, miner);
    Ok(())
}

/// Initialize the SolMotherlode account
pub async fn initialize_sol_motherlode(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
) -> Result<()> {
    let ix = godl_api::sdk::initialize_sol_motherlode(payer.pubkey());
    submit_transaction(rpc, payer, &[ix]).await?;
    println!("SolMotherlode account initialized successfully");
    Ok(())
}

/// Reconcile phantom StakeV2 accounts created by the PDA-substitution exploit.
///
/// A legitimate stake account always lives at its canonical PDA,
/// `stake_v2_pda(authority, id)`. Any StakeV2 whose address does not match that
/// derivation was substituted by the exploit. For each, ReconcileStakeV2 clamps
/// the recorded balance down to the GODL actually held in its vault and removes
/// the freed phantom weight from treasury.total_staked. Pass `dry_run` to only
/// report.
pub async fn reconcile_phantom_stakes(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
    dry_run: bool,
) -> Result<()> {
    use crate::rpc::get_program_accounts;
    use godl_api::state::{stake_v2_pda, StakeV2};

    let stakes: Vec<(Pubkey, StakeV2)> =
        get_program_accounts::<StakeV2>(rpc, godl_api::ID, vec![]).await?;
    let total = stakes.len();

    // A stake is phantom iff its address is not its canonical PDA.
    let mut phantom: Vec<Pubkey> = Vec::new();
    let mut phantom_weight: u128 = 0;
    for (addr, s) in &stakes {
        if *addr != stake_v2_pda(s.authority, s.id).0 {
            phantom.push(*addr);
            phantom_weight += s.weighted_units().unwrap_or(0) as u128;
        }
    }

    println!(
        "StakeV2 accounts: {} total, {} phantom (non-canonical PDA)",
        total,
        phantom.len()
    );
    println!(
        "Phantom weight to remove from total_staked: {} GODL",
        spl_token::amount_to_ui_amount(
            phantom_weight.min(u64::MAX as u128) as u64,
            godl_api::consts::TOKEN_DECIMALS
        )
    );

    if dry_run {
        for addr in &phantom {
            println!("  {addr}");
        }
        println!("(dry run — no transactions sent)");
        return Ok(());
    }

    const CHUNK: usize = 10;
    let sizes: Vec<usize> = phantom.chunks(CHUNK).map(|c| c.len()).collect();
    let batches: Vec<Vec<solana_sdk::instruction::Instruction>> = phantom
        .chunks(CHUNK)
        .map(|chunk| {
            chunk
                .iter()
                .map(|addr| godl_api::sdk::reconcile_stake_v2(payer.pubkey(), *addr))
                .collect()
        })
        .collect();

    let results = crate::transaction::send_and_confirm_transactions_in_parallel_blocking_v2(
        rpc, payer, batches,
    )
    .await?;

    let mut reconciled = 0usize;
    let mut failed = 0usize;
    for (size, res) in sizes.iter().zip(results.iter()) {
        if res.is_none() {
            reconciled += size;
        } else {
            failed += size;
        }
    }
    println!("Reconciled {reconciled} phantom stake(s), {failed} failed");
    Ok(())
}

/// Close phantom StakeV2 accounts (admin only), forfeiting their rewards and
/// sweeping the rent into the treasury.
///
/// Only non-canonical (exploit-era) accounts with a zero balance qualify: the
/// on-chain handler rejects canonical accounts (their owners close them via
/// CloseStakeV2) and non-empty ones (run `reconcile-phantom-stakes` first).
/// Pass `dry_run` to only report.
pub async fn close_phantom_stakes(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
    dry_run: bool,
) -> Result<()> {
    use crate::rpc::get_program_accounts;
    use godl_api::state::{stake_v2_pda, StakeV2};

    let stakes: Vec<(Pubkey, StakeV2)> =
        get_program_accounts::<StakeV2>(rpc, godl_api::ID, vec![]).await?;
    let total = stakes.len();

    // A stake is phantom iff its address is not its canonical PDA. Only empty
    // ones are closable; the rest need a reconcile pass first.
    let mut closable: Vec<Pubkey> = Vec::new();
    let mut needs_reconcile: Vec<Pubkey> = Vec::new();
    let mut forfeited_rewards: u128 = 0;
    let mut returned_gold: u128 = 0;
    for (addr, s) in &stakes {
        if *addr != stake_v2_pda(s.authority, s.id).0 {
            if s.balance == 0 {
                closable.push(*addr);
                forfeited_rewards += s.rewards as u128;
                returned_gold += s.stake_gold_accrued() / godl_api::state::STAKE_XAUT_SCALE;
            } else {
                needs_reconcile.push(*addr);
            }
        }
    }

    println!(
        "StakeV2 accounts: {} total, {} phantom closable, {} phantom still funded (reconcile first)",
        total,
        closable.len(),
        needs_reconcile.len()
    );
    println!(
        "Rewards to forfeit: {} GODL",
        spl_token::amount_to_ui_amount(
            forfeited_rewards.min(u64::MAX as u128) as u64,
            godl_api::consts::TOKEN_DECIMALS
        )
    );
    println!(
        "Stake gold returned to the staker pool: {} XAUt0 base units",
        returned_gold
    );
    for addr in &needs_reconcile {
        println!("  skipped (non-zero balance): {addr}");
    }

    if dry_run {
        for addr in &closable {
            println!("  {addr}");
        }
        println!("(dry run — no transactions sent)");
        return Ok(());
    }

    const CHUNK: usize = 10;
    let sizes: Vec<usize> = closable.chunks(CHUNK).map(|c| c.len()).collect();
    let batches: Vec<Vec<solana_sdk::instruction::Instruction>> = closable
        .chunks(CHUNK)
        .map(|chunk| {
            chunk
                .iter()
                .map(|addr| godl_api::sdk::close_phantom_stake_v2(payer.pubkey(), *addr))
                .collect()
        })
        .collect();

    let results = crate::transaction::send_and_confirm_transactions_in_parallel_blocking_v2(
        rpc, payer, batches,
    )
    .await?;

    let mut closed = 0usize;
    let mut failed = 0usize;
    for (size, res) in sizes.iter().zip(results.iter()) {
        if res.is_none() {
            closed += size;
        } else {
            failed += size;
        }
    }
    println!("Closed {closed} phantom stake(s), {failed} failed");
    Ok(())
}

/// Transfer GODL mint authority from the treasury PDA to the godl-mint
/// program's authority PDA.
pub async fn transfer_mint_authority(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
) -> Result<()> {
    let ix = godl_api::sdk::transfer_mint_authority(payer.pubkey());
    submit_transaction(rpc, payer, &[ix]).await?;
    Ok(())
}

/// Simulate the GODL mint authority transfer and print the PDAs involved.
pub async fn simulate_transfer_mint_authority(
    rpc: &RpcClient,
    payer: &solana_sdk::signer::keypair::Keypair,
) -> Result<()> {
    use crate::transaction::simulate_transaction;

    let treasury_address = godl_api::state::treasury_pda().0;
    let godl_mint_authority_address = godl_mint_api::state::authority_pda().0;
    println!(
        "GODL mint:                  {}",
        godl_api::consts::MINT_ADDRESS
    );
    println!("Current authority (treasury PDA):  {treasury_address}");
    println!("New authority (godl-mint PDA):     {godl_mint_authority_address}");
    println!("godl-mint program:                 {}", godl_mint_api::ID);

    let ix = godl_api::sdk::transfer_mint_authority(payer.pubkey());
    simulate_transaction(rpc, payer, &[ix]).await?;
    Ok(())
}
