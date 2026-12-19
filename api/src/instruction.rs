use steel::*;

// ENUM CURSOR: 73
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, TryFromPrimitive)]
pub enum GodlInstruction {
    // Miner
    Initialize = 1,
    ClaimSOL = 3,
    ClaimGODL = 4,
    InjectUnrefinedRewards = 41,
    Log = 8,

    // Staker
    Deposit = 10,
    Withdraw = 11,
    ClaimYield = 12,

    // Admin
    Bury = 13,
    PreBury = 14,
    SetAdmin = 15,
    SetFeeCollector = 16,
    SetSwapProgram = 17,
    SetVarAddress = 18,
    NewVar = 19,
    SetMotherlodeDenominator = 20,
    SetGodlPerRound = 21,
    WithdrawVault = 25,

    // Referral
    InitializeReferrer = 22,
    SetReferrer = 23,
    ClaimReferral = 24,

    // New instructions
    ClaimSOLAndFundAutomation = 27,
    FundAutomation = 29,
    BuryTokens = 30,
    InitializeSolMotherlode = 32,
    Deploy = 33,
    Checkpoint = 34,
    Reset = 35,
    Close = 36,
    Automate = 37,

    // Stake V2
    DepositV2 = 38,
    WithdrawV2 = 39,
    ClaimYieldV2 = 40,
    CompoundYieldV2 = 42,
    SetStakeExecutorV2 = 43,
    ReconcileStakeV2 = 53,

    InjectGodlMotherlode = 44,
    StakeNft = 45,
    UnstakeNft = 46,

    // OTC
    InitializeOtcTreasury = 47,
    FundGodlOtc = 48,
    ExecuteOtcTrade = 49,
    WithdrawSolOtc = 50,

    // Permissionless reset (liveness backstop for `Reset`).
    ResetPermissionless = 51,

    TransferMintAuthority = 52,

    // Stake weight reweight (sqrt curve).
    MigrateStakeWeight = 54,
    RebaseTotalStaked = 55,

    // Stake V2 lifecycle.
    CloseStakeV2 = 56,
    ClosePhantomStakeV2 = 57,
    TopUpStakeV2 = 58,
    MergeStakeV2 = 59,

    // Gold rewards (SOL motherlode -> XAUt0 for unrefined GODL holders).
    InitializeGoldVault = 60,
    CreateMinerExtended = 61,
    BuyGold = 62,
    DepositGold = 63,
    ClaimGold = 64,
    RebaseTotalUnclaimed = 65,
    /// `Checkpoint` plus the gold vault and miner extended accounts. The legacy `Checkpoint`
    /// keeps its account layout for clients that have not migrated yet; it must be retired
    /// before the first gold distribution because it changes `rewards_godl` without settling
    /// gold rewards.
    CheckpointWithMinerExtended = 66,
    /// Moves SOL from the sol motherlode into the gold vault's WSOL account; `BuyGold` follows in
    /// the same transaction (same split as `PreBury` / `Bury`).
    PreBuyGold = 67,
    /// `Deploy` plus the gold vault and miner extended accounts; creates the extended account
    /// next to the miner. Legacy `Deploy` expires with legacy `Checkpoint`.
    DeployWithMinerExtended = 68,
    /// Sets the round length and intermission (in slots) in `Config`, admin only. The first
    /// call after the upgrade that added those fields also grows the config account to the
    /// current layout.
    UpdateProtocolConfig = 69,
    ScheduleStakeGold = 70,
    ClaimStakeGold = 71,
    /// Apply both mining and jackpot amounts in a single admin action.
    SetRoundEmissions = 72,
    /// Swap SOL through Jupiter into a fresh 90-day stake owned by the buyer.
    BuyAndStake = 73,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Automate {
    pub amount: [u8; 8],
    pub deposit: [u8; 8],
    pub fee: [u8; 8],
    pub mask: [u8; 8],
    pub strategy: u8,
    pub claim_and_fund: u8,
    pub is_pooled: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Initialize {
    pub admin: [u8; 32],
    pub bury_authority: [u8; 32],
    pub fee_collector: [u8; 32],
    pub godl_per_round: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ClaimSOL {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ClaimSOLAndFundAutomation {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct FundAutomation {
    pub deposit: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ClaimGODL {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct InjectUnrefinedRewards {
    pub amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Deploy {
    pub amount: [u8; 8],
    pub squares: [u8; 4],
    pub is_pooled: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Log {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Reset {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ResetPermissionless {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct InitializeReferrer {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SetReferrer {
    pub referrer: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ClaimReferral {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Mine {
    pub nonce: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Swap {
    pub amount: [u8; 8],
    pub direction: u8,
    pub precision: u8,
    pub seed: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Uncommit {
    pub amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SetAdmin {
    pub admin: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SetFeeCollector {
    pub fee_collector: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SetGodlPerRound {
    pub godl_per_round: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct UpdateProtocolConfig {
    pub round_slots: [u8; 8],
    pub intermission_slots: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PreBury {
    pub bury_amount: [u8; 8],
    pub chest_amount: [u8; 8],
    pub admin_amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Bury {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct BuryTokens {
    pub amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Deposit {
    pub amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Withdraw {
    pub amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ClaimYield {
    pub amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct DepositV2 {
    pub id: [u8; 8],
    pub amount: [u8; 8],
    pub lock_duration: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct WithdrawV2 {
    pub id: [u8; 8],
    pub amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ClaimYieldV2 {
    pub id: [u8; 8],
    pub amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct CompoundYieldV2 {
    pub id: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SetStakeExecutorV2 {
    pub id: [u8; 8],
    pub executor: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ReconcileStakeV2 {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Checkpoint {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Close {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct NewVar {
    pub id: [u8; 8],
    pub commit: [u8; 32],
    pub samples: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SetMotherlodeDenominator {
    pub motherlode_denominator: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SetSwapProgram {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SetVarAddress {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct WithdrawVault {
    pub amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct InitializeSolMotherlode {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct InjectGodlMotherlode {
    pub amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct StakeNft {
    pub id: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct UnstakeNft {
    pub id: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct InitializeOtcTreasury {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct FundGodlOtc {
    pub amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ExecuteOtcTrade {
    pub stake_id: [u8; 8],
    pub sol_in: [u8; 8],
    pub godl_out: [u8; 8],
    pub godl_bonus: [u8; 8],
    pub expiry_slot: [u8; 8],
    pub lock_duration: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct WithdrawSolOtc {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct TransferMintAuthority {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct MigrateStakeWeight {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct RebaseTotalStaked {
    pub expected: [u8; 8],
    pub new_value: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct CloseStakeV2 {
    pub id: [u8; 8],
}

// The stake address is passed directly (like ReconcileStakeV2), so no args.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ClosePhantomStakeV2 {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct TopUpStakeV2 {
    pub id: [u8; 8],
    pub amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct MergeStakeV2 {
    pub target_id: [u8; 8],
    pub source_id: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct InitializeGoldVault {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct CreateMinerExtended {}

/// Instruction data is followed by the raw swap-program instruction data, exactly like `Bury`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct BuyGold {
    /// Minimum XAUt0 (base units) the swap must produce.
    pub min_xaut_out: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PreBuyGold {
    /// Lamports to move out of the sol motherlode into the gold vault's WSOL account.
    pub amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct DeployWithMinerExtended {
    pub amount: [u8; 8],
    pub squares: [u8; 4],
    pub is_pooled: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct DepositGold {
    pub amount: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ClaimGold {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ScheduleStakeGold {
    pub first_round: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ClaimStakeGold {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SetRoundEmissions {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct BuyAndStake {
    pub stake_id: [u8; 8],
    pub sol_in: [u8; 8],
    pub min_godl_out: [u8; 8],
    pub expiry_slot: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct CheckpointWithMinerExtended {}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct RebaseTotalUnclaimed {
    pub expected: [u8; 8],
    pub new_value: [u8; 8],
}

instruction!(GodlInstruction, Automate);
instruction!(GodlInstruction, Initialize);
instruction!(GodlInstruction, Close);
instruction!(GodlInstruction, Checkpoint);
instruction!(GodlInstruction, ClaimSOL);
instruction!(GodlInstruction, ClaimSOLAndFundAutomation);
instruction!(GodlInstruction, FundAutomation);
instruction!(GodlInstruction, ClaimGODL);
instruction!(GodlInstruction, InjectUnrefinedRewards);
instruction!(GodlInstruction, Deploy);
instruction!(GodlInstruction, Log);
instruction!(GodlInstruction, PreBury);
instruction!(GodlInstruction, Bury);
instruction!(GodlInstruction, BuryTokens);
instruction!(GodlInstruction, Reset);
instruction!(GodlInstruction, ResetPermissionless);
instruction!(GodlInstruction, SetAdmin);
instruction!(GodlInstruction, SetFeeCollector);
instruction!(GodlInstruction, SetGodlPerRound);
instruction!(GodlInstruction, Deposit);
instruction!(GodlInstruction, Withdraw);
instruction!(GodlInstruction, ClaimYield);
instruction!(GodlInstruction, DepositV2);
instruction!(GodlInstruction, WithdrawV2);
instruction!(GodlInstruction, ClaimYieldV2);
instruction!(GodlInstruction, CompoundYieldV2);
instruction!(GodlInstruction, SetStakeExecutorV2);
instruction!(GodlInstruction, ReconcileStakeV2);
instruction!(GodlInstruction, NewVar);
instruction!(GodlInstruction, SetMotherlodeDenominator);
instruction!(GodlInstruction, SetSwapProgram);
instruction!(GodlInstruction, SetVarAddress);
instruction!(GodlInstruction, InitializeReferrer);
instruction!(GodlInstruction, SetReferrer);
instruction!(GodlInstruction, ClaimReferral);
instruction!(GodlInstruction, WithdrawVault);
instruction!(GodlInstruction, InitializeSolMotherlode);
instruction!(GodlInstruction, InjectGodlMotherlode);
instruction!(GodlInstruction, StakeNft);
instruction!(GodlInstruction, UnstakeNft);
instruction!(GodlInstruction, InitializeOtcTreasury);
instruction!(GodlInstruction, FundGodlOtc);
instruction!(GodlInstruction, ExecuteOtcTrade);
instruction!(GodlInstruction, WithdrawSolOtc);
instruction!(GodlInstruction, TransferMintAuthority);
instruction!(GodlInstruction, MigrateStakeWeight);
instruction!(GodlInstruction, RebaseTotalStaked);
instruction!(GodlInstruction, CloseStakeV2);
instruction!(GodlInstruction, ClosePhantomStakeV2);
instruction!(GodlInstruction, TopUpStakeV2);
instruction!(GodlInstruction, MergeStakeV2);
instruction!(GodlInstruction, InitializeGoldVault);
instruction!(GodlInstruction, CreateMinerExtended);
instruction!(GodlInstruction, BuyGold);
instruction!(GodlInstruction, DepositGold);
instruction!(GodlInstruction, ClaimGold);
instruction!(GodlInstruction, ScheduleStakeGold);
instruction!(GodlInstruction, ClaimStakeGold);
instruction!(GodlInstruction, SetRoundEmissions);
instruction!(GodlInstruction, BuyAndStake);
instruction!(GodlInstruction, RebaseTotalUnclaimed);
instruction!(GodlInstruction, CheckpointWithMinerExtended);
instruction!(GodlInstruction, PreBuyGold);
instruction!(GodlInstruction, DeployWithMinerExtended);
instruction!(GodlInstruction, UpdateProtocolConfig);
