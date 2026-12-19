mod commands;
mod display;
mod jupiter;
mod rpc;
mod transaction;

use std::path::PathBuf;

use anyhow::Context;
use clap::{Parser, Subcommand};
use commands::*;
use solana_client::nonblocking::rpc_client::RpcClient;
use solana_sdk::commitment_config::CommitmentConfig;
use solana_sdk::signature::Signer;
use solana_sdk::{keccak, pubkey::Pubkey, signature::read_keypair_file};

fn parse_keccak_hash(s: &str) -> Result<keccak::Hash, String> {
    // Remove 0x prefix if present
    let s = s.strip_prefix("0x").unwrap_or(s);

    // Decode hex string to bytes
    let bytes = hex::decode(s).map_err(|e| format!("Failed to decode hex string: {}", e))?;

    // Ensure we have exactly 32 bytes
    if bytes.len() != 32 {
        return Err(format!("Hash must be 32 bytes, got {}", bytes.len()));
    }

    // Convert to array and create Hash
    let mut hash_bytes = [0u8; 32];
    hash_bytes.copy_from_slice(&bytes);
    Ok(keccak::Hash::new(&hash_bytes))
}

#[derive(Parser)]
#[command(
    name = "godl",
    about = "Improved CLI for interacting with the GODL program",
    version
)]
struct Cli {
    #[arg(long, env = "RPC", help = "RPC endpoint URL")]
    rpc: String,
    #[arg(
        long,
        env = "KEYPAIR",
        value_name = "PATH",
        help = "Path to the payer keypair file"
    )]
    keypair: PathBuf,
    #[arg(
        long,
        env = "JUP_API_KEY",
        help = "Jupiter Swap V2 API key (required for the bury commands)"
    )]
    jup_api_key: Option<String>,
    #[arg(
        long,
        env = "JUP_API_BASE_URL",
        default_value = jupiter::DEFAULT_BASE_URL,
        help = "Jupiter Swap API base URL"
    )]
    jup_api_base_url: String,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum Commands {
    Automations,
    Clock,
    Claim,
    InitializeReferrer,
    SetReferrer {
        #[arg(long, help = "Referrer authority address", value_name = "PUBKEY")]
        referrer_authority: Option<Pubkey>,
    },
    ClaimReferral,
    Board,
    Config,
    Bury {
        #[arg(long, help = "Amount in SOL to swap")]
        amount: f64,
        #[arg(long, help = "Send GODL to warchest instead of burning")]
        no_burn: bool,
    },
    BuryListen {
        #[arg(long, help = "Amount in SOL to swap")]
        amount: f64,
        #[arg(long, help = "Send GODL to warchest instead of burning")]
        no_burn: bool,
    },
    ManualBury {
        #[arg(long, help = "Amount of GODL to bury (decimal)")]
        amount: f64,
        #[arg(long, help = "Send GODL to warchest instead of burning")]
        no_burn: bool,
    },
    ManualBuryListen {
        #[arg(long, help = "Amount of GODL threshold (decimal)")]
        amount: f64,
        #[arg(long, help = "Send GODL to warchest instead of burning")]
        no_burn: bool,
    },
    Reset {
        #[arg(long, help = "Authority of the top miner for pooled payout")]
        top_miner: Option<Pubkey>,
    },
    Crank,
    Treasury,
    Miner {
        #[arg(long, help = "Miner authority address")]
        authority: Option<Pubkey>,
    },
    Deploy {
        #[arg(long, help = "Deployment amount in lamports")]
        amount: u64,
        #[arg(long, help = "Square index to deploy to (0-24)")]
        square: u64,
        #[arg(long, help = "Deploy using mining pool")]
        pooled: bool,
    },
    Stake {
        #[arg(long, help = "Stake authority address")]
        authority: Option<Pubkey>,
    },
    Explore,
    DeployAll {
        #[arg(long, help = "Deployment amount in lamports")]
        amount: u64,
        #[arg(long, help = "Deploy using mining pool")]
        pooled: bool,
    },
    Round {
        #[arg(long, help = "Round identifier")]
        id: u64,
    },
    SetAdmin,
    SetFeeCollector {
        #[arg(long, help = "New fee collector address")]
        fee_collector: Pubkey,
    },
    Ata {
        #[arg(long, help = "User address")]
        user: Pubkey,
    },
    Checkpoint {
        #[arg(long, help = "Miner authority address")]
        authority: Option<Pubkey>,
    },
    CheckpointAll,
    CheckpointRounds,
    CloseAll,
    CloseRounds,
    ParticipatingMiners {
        #[arg(long, help = "Round identifier")]
        id: u64,
    },
    NewVar {
        #[arg(long, help = "Provider authority address")]
        provider: Pubkey,
        #[arg(long, help = "Commit hash (hex string, with or without 0x prefix)", value_parser = parse_keccak_hash)]
        commit: keccak::Hash,
        #[arg(long, help = "Number of samples")]
        samples: u64,
    },
    SetMotherlodeDenominator {
        #[arg(
            long,
            help = "Return to a divisor instead of a fixed jackpot contribution"
        )]
        motherlode_denominator: u64,
    },
    SetGodlPerRound {
        #[arg(long, help = "Winning square reward in GODL base units")]
        godl_per_round: u64,
    },
    /// Set 5 GODL for the winning square and 3 GODL for the motherlode per eligible reset.
    SetRoundEmissions,
    UpdateProtocolConfig {
        #[arg(
            long,
            help = "Mining slots per round (defaults to the current on-chain value)"
        )]
        round_slots: Option<u64>,
        #[arg(
            long,
            help = "Intermission slots after end_slot (defaults to the current on-chain value)"
        )]
        intermission_slots: Option<u64>,
    },
    SetSwapProgram {
        #[arg(long, help = "Swap program address")]
        swap_program: Pubkey,
    },
    SetVarAddress {
        #[arg(long, help = "New VAR account address")]
        var: Pubkey,
    },
    WithdrawVault {
        #[arg(long, help = "Amount in lamports to withdraw from treasury vault")]
        amount: u64,
    },
    SimulateWithdrawVault {
        #[arg(long, help = "Amount in lamports to withdraw from treasury vault")]
        amount: u64,
    },
    WithdrawSolOtc,
    /// Reconcile phantom StakeV2 accounts from the PDA-substitution exploit (admin only).
    ReconcilePhantomStakes {
        #[arg(long, help = "Only report phantom accounts; do not send transactions")]
        dry_run: bool,
    },
    /// Migrate all StakeV2 accounts to the sqrt weight curve (permissionless crank).
    MigrateStakes {
        #[arg(long, help = "Only report unmigrated accounts; do not send transactions")]
        dry_run: bool,
    },
    /// Recompute the true stake weight sum and compare to treasury.total_staked (read-only).
    VerifyStakeWeights,
    /// CAS treasury.total_staked to the recomputed true sum (admin only; post-sweep backstop).
    RebaseTotalStaked {
        #[arg(long, help = "Only print expected/new values; do not send a transaction")]
        dry_run: bool,
    },
    /// Close an empty stake account, claiming pending rewards and reclaiming rent.
    CloseStake {
        #[arg(long, help = "Stake account identifier")]
        id: u64,
    },
    /// Top up an existing stake with additional GODL (restarts the lock from now).
    TopUpStake {
        #[arg(long, help = "Stake account identifier")]
        id: u64,
        #[arg(long, help = "Amount of GODL to deposit (decimal, e.g. 1.5)")]
        amount: f64,
    },
    /// Merge one stake into another; longer lock wins and restarts from now.
    MergeStake {
        #[arg(long, help = "Stake that survives the merge")]
        target_id: u64,
        #[arg(long, help = "Stake that is folded in and closed")]
        source_id: u64,
    },
    /// Close empty phantom StakeV2 accounts, forfeiting rewards (admin only).
    ClosePhantomStakes {
        #[arg(long, help = "Only report closable accounts; do not send transactions")]
        dry_run: bool,
    },
    InitializeSolMotherlode,
    InjectGodlMotherlode {
        #[arg(long, help = "Amount of GODL to inject (decimal, e.g. 1.5)")]
        amount: f64,
    },
    InjectUnrefinedRewards {
        #[arg(long, help = "Miner authority address")]
        miner: Pubkey,
        #[arg(long, help = "Amount of GODL to inject (e.g. 100, 500)")]
        amount: f64,
    },
    Keys {
        #[arg(long, help = "Authority address")]
        authority: Option<Pubkey>,
    },
    Lut,
    TransferMintAuthority,
    SimulateTransferMintAuthority,
    /// Ensure the ProgramData account is large enough for the built binary, extending if needed.
    /// Create the gold vault PDA and its WSOL / XAUt0 token accounts (deployer only).
    InitializeGoldVault,
    /// Show the gold vault, the sol motherlode, and optionally a miner's gold rewards.
    Gold {
        #[arg(long, help = "Miner authority address")]
        authority: Option<Pubkey>,
    },
    /// One-shot creation of MinerExtended accounts for every unrefined GODL holder.
    CreateMinerExtendedAll {
        #[arg(long, help = "Print the plan without sending transactions")]
        dry_run: bool,
        #[arg(
            long,
            help = "Create for every miner account, not only unrefined holders and pending checkpoints"
        )]
        all: bool,
    },
    /// Compare treasury.total_unclaimed with the sum of unrefined GODL over all miners.
    AuditUnclaimed,
    /// Admin CAS of treasury.total_unclaimed onto the audited sum.
    RebaseTotalUnclaimed {
        #[arg(long, help = "Print the CAS without sending it")]
        dry_run: bool,
    },
    /// Swap SOL from the sol motherlode into XAUt0 and distribute it to unrefined holders.
    BuyGold {
        #[arg(long, help = "Amount in SOL to swap")]
        amount: f64,
        #[arg(long, default_value_t = 0.0, help = "Minimum XAUt0 to accept (decimal)")]
        min_out: f64,
        #[arg(long, help = "Comma-separated Jupiter DEX labels to restrict routing")]
        dexes: Option<String>,
    },
    /// Poll the sol motherlode and buy gold whenever it holds at least `amount` SOL.
    BuyGoldListen {
        #[arg(long, help = "Amount in SOL to swap per buy")]
        amount: f64,
        #[arg(long, default_value_t = 0.0, help = "Minimum XAUt0 to accept (decimal)")]
        min_out: f64,
        #[arg(long, help = "Comma-separated Jupiter DEX labels to restrict routing")]
        dexes: Option<String>,
    },
    /// Move XAUt0 from the signer into the gold vault and distribute it (bury authority).
    DepositGold {
        #[arg(long, help = "Amount of XAUt0 to deposit (decimal)")]
        amount: f64,
    },
    /// Buy GODL through Jupiter and lock all proceeds in a new 90-day stake.
    BuyAndStake {
        #[arg(long, help = "New stake id")]
        id: u64,
        #[arg(long, help = "SOL input in lamports")]
        lamports: u64,
        #[arg(long, help = "Minimum GODL output in base units")]
        min_godl_out: u64,
    },
    /// Claim the XAUt0 earned on unrefined GODL.
    ClaimGold,
    /// Schedule the first mining round funding weighted stake gold (admin). Can be moved, or
    /// cancelled with 0, until that round opens.
    ScheduleStakeGold {
        #[arg(long, help = "A future round id, or 0 to cancel a pending schedule")]
        first_round: u64,
    },
    /// Collect stake gold from the provided V2 ids, V1 stake and wallet carry.
    ClaimStakeGold {
        #[arg(long, value_delimiter = ',')]
        ids: Vec<u64>,
        #[arg(long)]
        legacy: bool,
    },
    ExtendProgram {
        #[arg(
            long,
            default_value = "target/deploy/godl.so",
            help = "Path to the freshly built program binary"
        )]
        so_path: String,
        #[arg(
            long,
            default_value_t = 8192,
            help = "Extra bytes to add beyond the binary size"
        )]
        headroom: u64,
        #[arg(
            long,
            default_value_t = 0.1,
            help = "Hard spend cap on rent, in SOL"
        )]
        max_sol: f64,
        #[arg(long, help = "Skip the confirmation prompt and execute")]
        yes: bool,
    },
}

fn build_jupiter_client(cli: &Cli) -> anyhow::Result<jupiter::JupiterClient> {
    let api_key = cli
        .jup_api_key
        .as_deref()
        .context("JUP_API_KEY is required for bury commands (set in .env or pass --jup-api-key)")?;
    Ok(jupiter::JupiterClient::new(&cli.jup_api_base_url, api_key))
}

#[tokio::main]
async fn main() -> Result<(), anyhow::Error> {
    // Load .env file if it exists (silently ignore if not found)
    let _ = dotenvy::dotenv();

    let cli = Cli::parse();
    let payer = read_keypair_file(&cli.keypair).map_err(|err| {
        anyhow::anyhow!(
            "Failed to read keypair from path {}: {err}",
            cli.keypair.to_string_lossy()
        )
    })?;
    let rpc = RpcClient::new_with_commitment(cli.rpc.clone(), CommitmentConfig::processed());

    match cli.command {
        Commands::Automations => {
            log_automations(&rpc).await?;
        }
        Commands::Clock => {
            log_clock(&rpc).await?;
        }
        Commands::Claim => {
            claim(&rpc, &payer).await?;
        }
        Commands::InitializeReferrer => {
            initialize_referrer_cmd(&rpc, &payer).await?;
        }
        Commands::SetReferrer { referrer_authority } => {
            set_referrer_cmd(&rpc, &payer, referrer_authority).await?;
        }
        Commands::ClaimReferral => {
            claim_referral_cmd(&rpc, &payer).await?;
        }
        Commands::Board => {
            log_board(&rpc).await?;
        }
        Commands::Config => {
            log_config(&rpc).await?;
        }
        Commands::Bury { amount, no_burn } => {
            let jup = build_jupiter_client(&cli)?;
            bury(&rpc, &payer, amount, &jup, no_burn).await?;
        }
        Commands::BuryListen { amount, no_burn } => {
            let jup = build_jupiter_client(&cli)?;
            bury_listen(&rpc, &payer, amount, &jup, no_burn).await?;
        }
        Commands::ManualBury { amount, no_burn } => {
            manual_bury(&rpc, &payer, amount, no_burn).await?;
        }
        Commands::ManualBuryListen { amount, no_burn } => {
            manual_bury_listen(&rpc, &payer, amount, no_burn).await?;
        }
        Commands::Reset { top_miner } => {
            reset(&rpc, &payer, top_miner).await?;
        }
        Commands::Crank => {
            crank(&rpc, &payer).await?;
        }
        Commands::Treasury => {
            log_treasury(&rpc).await?;
        }
        Commands::Miner { authority } => {
            log_miner(&rpc, &payer, authority).await?;
        }
        Commands::Deploy {
            amount,
            square,
            pooled,
        } => {
            deploy(&rpc, &payer, amount, square, pooled).await?;
        }
        Commands::Stake { authority } => {
            log_stake(&rpc, &payer, authority).await?;
        }
        Commands::Explore => {
            explore(&rpc).await?;
        }
        Commands::DeployAll { amount, pooled } => {
            deploy_all(&rpc, &payer, amount, pooled).await?;
        }
        Commands::Round { id } => {
            log_round(&rpc, id).await?;
        }
        Commands::SetAdmin => {
            set_admin(&rpc, &payer).await?;
        }
        Commands::SetFeeCollector { fee_collector } => {
            set_fee_collector(&rpc, &payer, fee_collector).await?;
        }
        Commands::Ata { user } => {
            ata(&rpc, &payer, user).await?;
        }
        Commands::Checkpoint { authority } => {
            checkpoint(&rpc, &payer, authority).await?;
        }
        Commands::CheckpointAll => {
            checkpoint_all(&rpc, &payer).await?;
        }
        Commands::CheckpointRounds => {
            checkpoint_rounds(&rpc, &payer).await?;
        }
        Commands::CloseAll => {
            close_all(&rpc, &payer).await?;
        }
        Commands::CloseRounds => {
            close_rounds(&rpc, &payer).await?;
        }
        Commands::ParticipatingMiners { id } => {
            participating_miners(&rpc, id).await?;
        }
        Commands::NewVar {
            provider,
            commit,
            samples,
        } => {
            new_var(&rpc, &payer, provider, commit, samples).await?;
        }
        Commands::SetMotherlodeDenominator {
            motherlode_denominator,
        } => {
            set_motherlode_denominator(&rpc, &payer, motherlode_denominator).await?;
        }
        Commands::SetGodlPerRound { godl_per_round } => {
            set_godl_per_round(&rpc, &payer, godl_per_round).await?;
        }
        Commands::SetRoundEmissions => {
            let ix = godl_api::sdk::set_round_emissions(payer.pubkey());
            transaction::submit_transaction(&rpc, &payer, &[ix]).await?;
        }
        Commands::UpdateProtocolConfig {
            round_slots,
            intermission_slots,
        } => {
            update_protocol_config(&rpc, &payer, round_slots, intermission_slots).await?;
        }
        Commands::SetSwapProgram { swap_program } => {
            set_swap_program(&rpc, &payer, swap_program).await?;
        }
        Commands::SetVarAddress { var } => {
            set_var_address(&rpc, &payer, var).await?;
        }
        Commands::WithdrawVault { amount } => {
            withdraw_vault(&rpc, &payer, amount).await?;
        }
        Commands::SimulateWithdrawVault { amount } => {
            simulate_withdraw_vault(&rpc, &payer, amount).await?;
        }
        Commands::ReconcilePhantomStakes { dry_run } => {
            reconcile_phantom_stakes(&rpc, &payer, dry_run).await?;
        }
        Commands::MigrateStakes { dry_run } => {
            migrate_stakes(&rpc, &payer, dry_run).await?;
        }
        Commands::VerifyStakeWeights => {
            verify_stake_weights(&rpc).await?;
        }
        Commands::RebaseTotalStaked { dry_run } => {
            rebase_total_staked(&rpc, &payer, dry_run).await?;
        }
        Commands::CloseStake { id } => {
            close_stake(&rpc, &payer, id).await?;
        }
        Commands::TopUpStake { id, amount } => {
            top_up_stake(&rpc, &payer, id, amount).await?;
        }
        Commands::MergeStake {
            target_id,
            source_id,
        } => {
            merge_stake(&rpc, &payer, target_id, source_id).await?;
        }
        Commands::ClosePhantomStakes { dry_run } => {
            close_phantom_stakes(&rpc, &payer, dry_run).await?;
        }
        Commands::WithdrawSolOtc => {
            withdraw_sol_otc(&rpc, &payer).await?;
        }
        Commands::InitializeSolMotherlode => {
            initialize_sol_motherlode(&rpc, &payer).await?;
        }
        Commands::InjectGodlMotherlode { amount } => {
            inject_godl_motherlode(&rpc, &payer, amount).await?;
        }
        Commands::InjectUnrefinedRewards { miner, amount } => {
            inject_unrefined_rewards(&rpc, &payer, miner, amount).await?;
        }
        Commands::Keys { authority } => {
            keys(
                &rpc,
                authority.unwrap_or_else(|| payer.try_pubkey().unwrap()),
            )
            .await?;
        }
        Commands::Lut => {
            lut(&rpc, &payer).await?;
        }
        Commands::TransferMintAuthority => {
            transfer_mint_authority(&rpc, &payer).await?;
        }
        Commands::SimulateTransferMintAuthority => {
            simulate_transfer_mint_authority(&rpc, &payer).await?;
        }
        Commands::InitializeGoldVault => {
            initialize_gold_vault(&rpc, &payer).await?;
        }
        Commands::Gold { authority } => {
            gold_info(&rpc, authority).await?;
        }
        Commands::CreateMinerExtendedAll { dry_run, all } => {
            create_miner_extended_all(&rpc, &payer, dry_run, all).await?;
        }
        Commands::AuditUnclaimed => {
            audit_unclaimed(&rpc).await?;
        }
        Commands::RebaseTotalUnclaimed { dry_run } => {
            rebase_total_unclaimed(&rpc, &payer, dry_run).await?;
        }
        Commands::BuyGold {
            amount,
            min_out,
            ref dexes,
        } => {
            let jup = build_jupiter_client(&cli)?;
            buy_gold(&rpc, &payer, amount, min_out, dexes.as_deref(), &jup).await?;
        }
        Commands::BuyGoldListen {
            amount,
            min_out,
            ref dexes,
        } => {
            let jup = build_jupiter_client(&cli)?;
            buy_gold_listen(&rpc, &payer, amount, min_out, dexes.as_deref(), &jup).await?;
        }
        Commands::DepositGold { amount } => {
            deposit_gold(&rpc, &payer, amount).await?;
        }
        Commands::ScheduleStakeGold { first_round } => {
            schedule_stake_gold(&rpc, &payer, first_round).await?;
        }
        Commands::ClaimStakeGold { ids, legacy } => {
            claim_stake_gold(&rpc, &payer, legacy, &ids).await?;
        }
        Commands::BuyAndStake {
            id,
            lamports,
            min_godl_out,
        } => {
            anyhow::ensure!(
                lamports > 0 && min_godl_out > 0,
                "Both amounts must be positive"
            );
            let expiry = rpc.get_slot().await?.saturating_add(75);
            let ix =
                godl_api::sdk::buy_and_stake(payer.pubkey(), id, lamports, min_godl_out, expiry);
            transaction::submit_transaction_core(&rpc, &payer, &[ix], Some(400_000), None, true)
                .await?;
        }
        Commands::ClaimGold => {
            claim_gold(&rpc, &payer).await?;
        }
        Commands::ExtendProgram {
            so_path,
            headroom,
            max_sol,
            yes,
        } => {
            extend_program(
                &rpc,
                &payer,
                ExtendArgs {
                    program_id: godl_api::ID,
                    so_path,
                    headroom,
                    max_sol,
                    yes,
                },
            )
            .await?;
        }
    }

    Ok(())
}
