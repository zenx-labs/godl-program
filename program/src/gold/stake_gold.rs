use godl_api::prelude::*;
use steel::*;

pub fn process_schedule_stake_gold(accounts: &[AccountInfo<'_>], data: &[u8]) -> ProgramResult {
    let first = u64::from_le_bytes(ScheduleStakeGold::try_from_bytes(data)?.first_round);
    let [signer, config_info, board_info, vault_info] = accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    signer.is_signer()?;
    // The old checkpoint has no vault and can only apply the historical fee.
    if Clock::get()?.unix_timestamp < LEGACY_INSTRUCTION_EXPIRY_TS {
        return Err(GodlError::GoldDistributionLocked.into());
    }
    let config = config_info
        .is_writable()?
        .has_seeds(&[CONFIG], &godl_api::ID)?
        .as_account_mut::<Config>(&godl_api::ID)?
        .assert_mut_err(|c| c.admin == *signer.key, GodlError::NotAuthorized.into())?;
    let board = board_info
        .has_seeds(&[BOARD], &godl_api::ID)?
        .as_account::<Board>(&godl_api::ID)?;
    let vault = vault_info
        .is_writable()?
        .has_seeds(&[GOLD_VAULT], &godl_api::ID)?
        .as_account_mut::<GoldVault>(&godl_api::ID)?;
    // The schedule can be moved, or cancelled with zero, until the scheduled round opens.
    // From then on miners have deployed under the new rate and it stays in force.
    let scheduled = config.stake_gold_round;
    let started = scheduled != 0 && board.round_id >= u64::from(scheduled);
    if started
        || (first == 0 && scheduled == 0)
        || (first != 0 && first <= board.round_id)
        || first > u32::MAX as u64
        || vault.stake_gold_round != scheduled
        || config.stake_gold_lamports != 0
        || config.staged_stake_lamports != 0
        || config.pending_stake_xaut != 0
        || vault.stake_factor != [0; 16]
        || vault.stake_outstanding != 0
        || vault.stake_split_carry != 0
    {
        return Err(GodlError::InvalidProtocolConfig.into());
    }
    config.stake_gold_round = first as u32;
    vault.stake_gold_round = first as u32;
    Ok(())
}

pub fn stake_gold_vault<'a>(info: &'a AccountInfo<'_>) -> Result<&'a GoldVault, ProgramError> {
    info.has_seeds(&[GOLD_VAULT], &godl_api::ID)?
        .as_account::<GoldVault>(&godl_api::ID)
}

pub fn wallet_gold<'a, 'info>(
    wallet: &'a AccountInfo<'info>,
    signer: &AccountInfo<'info>,
    system: &AccountInfo<'info>,
) -> Result<&'a mut StakeGold, ProgramError> {
    let seeds = &[STAKE_GOLD, signer.key.as_ref()];
    wallet.is_writable()?.has_seeds(seeds, &godl_api::ID)?;
    if wallet.data_is_empty() {
        create_program_account::<StakeGold>(wallet, system, signer, &godl_api::ID, seeds)?;
    }
    wallet.as_account_mut::<StakeGold>(&godl_api::ID)
}

/// Settle any subset of the signer's positions into one wallet carry. Remaining
/// accounts are the optional legacy stake (read only) and writable V2 positions.
/// A wallet with only carry from closed positions may claim without any positions.
pub fn process_claim_stake_gold(accounts: &[AccountInfo<'_>], data: &[u8]) -> ProgramResult {
    ClaimStakeGold::try_from_bytes(data)?;
    let [signer, wallet_info, vault_info, vault_tokens, recipient, mint, system, token, ata, positions @ ..] =
        accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    signer.is_signer()?.is_writable()?;
    let vault = vault_info
        .is_writable()?
        .has_seeds(&[GOLD_VAULT], &godl_api::ID)?
        .as_account_mut::<GoldVault>(&godl_api::ID)?;
    vault_tokens
        .is_writable()?
        .as_associated_token_account(vault_info.key, &XAUT_MINT)?;
    mint.has_address(&XAUT_MINT)?.as_mint()?;
    recipient.is_writable()?.has_address(
        &spl_associated_token_account::get_associated_token_address(signer.key, &XAUT_MINT),
    )?;
    system.is_program(&system_program::ID)?;
    token.is_program(&spl_token::ID)?;
    ata.is_program(&spl_associated_token_account::ID)?;
    let wallet = wallet_gold(wallet_info, signer, system)?;
    let legacy = stake_pda(*signer.key).0;
    for (i, info) in positions.iter().enumerate() {
        if positions[..i].iter().any(|other| other.key == info.key) {
            return Err(ProgramError::InvalidArgument);
        }
        if *info.key == legacy {
            let stake = info
                .as_account::<Stake>(&godl_api::ID)?
                .assert(|s| s.authority == *signer.key)?;
            wallet.sync_legacy(vault, stake.balance)?;
        } else {
            let stake = info
                .is_writable()?
                .as_account_mut::<StakeV2>(&godl_api::ID)?
                .assert_mut(|s| s.authority == *signer.key)?;
            info.has_seeds(
                &[STAKE_V2, signer.key.as_ref(), &stake.id.to_le_bytes()],
                &godl_api::ID,
            )?;
            stake.sync_stake_gold(vault)?;
            wallet.credit(stake.take_stake_gold())?;
        }
    }
    let amount = wallet.claim()?;
    if amount == 0 {
        return Ok(());
    }
    vault.record_claim(amount, true)?;
    if recipient.data_is_empty() {
        create_associated_token_account(signer, signer, recipient, mint, system, token, ata)?;
    } else {
        recipient.as_associated_token_account(signer.key, &XAUT_MINT)?;
    }
    transfer_signed(
        vault_info,
        vault_tokens,
        recipient,
        token,
        amount,
        &[GOLD_VAULT],
    )?;
    Ok(())
}
