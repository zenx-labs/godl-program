use steel::*;

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq, IntoPrimitive)]
#[repr(u32)]
pub enum GodlError {
    #[error("Amount too small")]
    AmountTooSmall = 0,

    #[error("Not authorized")]
    NotAuthorized = 1,

    #[error("Invalid referrer account")]
    InvalidReferrerAccount = 2,

    #[error("Invalid lock duration")]
    InvalidLockDuration = 3,

    #[error("Stake is locked")]
    StakeLocked = 4,

    #[error("Stake is locked")]
    StakeUnlocked = 5,

    #[error("Stake V2 is not released yet")]
    StakeV2NotReleased = 6,

    #[error("Stake amount too large")]
    StakeOverflow = 7,

    #[error("Miner has already deployed in this round")]
    AlreadyDeployedThisRound = 8,

    #[error("Stake account already exists")]
    StakeAlreadyExists = 9,

    #[error("NFT already staked to this account")]
    NftAlreadyStaked = 10,

    #[error("No NFT staked to this account")]
    NftNotStaked = 11,

    #[error("NFT does not belong to the required collection")]
    InvalidCollection = 12,

    #[error("OTC treasury has insufficient GODL balance")]
    InsufficientOtcGodlBalance = 13,

    #[error("OTC quote has expired")]
    OtcQuoteExpired = 14,

    #[error("Total staked does not match the expected value")]
    RebaseMismatch = 15,

    #[error("Stake balance must be zero to close")]
    StakeNotEmpty = 16,

    #[error("Stake account is canonical, not a phantom")]
    StakeNotPhantom = 17,

    #[error("Cannot merge a stake account with itself")]
    MergeSameStake = 18,

    #[error("V1 staking deposits are disabled; use DepositV2")]
    StakeV1Deprecated = 19,

    #[error("Gold swap produced less XAUt0 than the minimum")]
    GoldSlippageExceeded = 20,

    #[error("Insufficient sol motherlode balance")]
    InsufficientMotherlodeBalance = 21,

    #[error("Legacy checkpoint has expired; use CheckpointWithMinerExtended")]
    LegacyCheckpointExpired = 22,

    #[error("Gold distribution is locked until the legacy instructions expire")]
    GoldDistributionLocked = 23,

    #[error("Miner extended account is missing; create it first")]
    MinerExtendedMissing = 24,

    #[error("Legacy deploy has expired; use DeployWithMinerExtended")]
    LegacyDeployExpired = 25,

    #[error("Protocol config value is out of range")]
    InvalidProtocolConfig = 26,

    #[error("Buy and Stake quote has expired")]
    BuyStakeExpired = 27,

    #[error("Buy and Stake did not fill the requested SOL input and minimum GODL output")]
    BuyStakeFill = 28,

    #[error("Buy and Stake positions cannot be topped up or merged")]
    BuyStakeRestricted = 29,
}

error!(GodlError);
