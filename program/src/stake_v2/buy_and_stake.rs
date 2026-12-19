use godl_api::prelude::*;
use solana_program::program::set_return_data;
use steel::*;

/// Only the new stake signs the swap. The buyer funds its WSOL account and
/// the matching GODL vault receives the output directly.
pub fn process_buy_and_stake(accounts: &[AccountInfo<'_>], data: &[u8]) -> ProgramResult {
    let args = BuyAndStake::try_from_bytes(data)?;
    let id = u64::from_le_bytes(args.stake_id);
    let amount = u64::from_le_bytes(args.sol_in);
    let minimum = u64::from_le_bytes(args.min_godl_out);
    let clock = Clock::get()?;
    if amount == 0 || minimum == 0 {
        return Err(GodlError::AmountTooSmall.into());
    }
    if clock.slot > u64::from_le_bytes(args.expiry_slot) {
        return Err(GodlError::BuyStakeExpired.into());
    }
    let [buyer, stake_info, treasury_info, gold, godl, sol, output, input, system, token, associated, market @ ..] =
        accounts
    else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    buyer.is_signer()?.is_writable()?;
    let seeds: &[&[u8]] = &[STAKE_V2, buyer.key.as_ref(), &args.stake_id];
    stake_info.is_writable()?.has_seeds(seeds, &godl_api::ID)?;
    if !stake_info.data_is_empty() {
        return Err(GodlError::StakeAlreadyExists.into());
    }
    treasury_info
        .is_writable()?
        .has_seeds(&[TREASURY], &godl_api::ID)?;
    let vault = crate::gold::stake_gold_vault(gold)?;
    godl.has_address(&MINT_ADDRESS)?.as_mint()?;
    sol.has_address(&SOL_MINT)?.as_mint()?;
    system.is_program(&system_program::ID)?;
    token.is_program(&spl_token::ID)?;
    associated.is_program(&spl_associated_token_account::ID)?;
    let [jup, event, damm, authority, pool, pool_godl, pool_sol, damm_event] = market else {
        return Err(ProgramError::InvalidArgument);
    };
    jup.is_program(&JUPITER_PROGRAM)?;
    event.has_address(&JUPITER_EVENT_AUTHORITY)?;
    damm.is_program(&DAMM_V2_PROGRAM)?;
    authority.has_address(&DAMM_V2_AUTHORITY)?;
    pool.is_writable()?.has_address(&GODL_SOL_POOL)?;
    pool_godl.is_writable()?.has_address(&GODL_POOL_VAULT)?;
    pool_sol.is_writable()?.has_address(&SOL_POOL_VAULT)?;
    damm_event.has_address(&DAMM_V2_EVENT_AUTHORITY)?;

    create_program_account::<StakeV2>(stake_info, system, buyer, &godl_api::ID, seeds)?;
    for (ata, mint) in [(input, sol), (output, godl)] {
        if ata.is_writable()?.data_is_empty() {
            create_associated_token_account(
                buyer, stake_info, ata, mint, system, token, associated,
            )?;
        }
        ata.as_associated_token_account(stake_info.key, mint.key)?;
    }
    let before = output
        .as_associated_token_account(stake_info.key, godl.key)?
        .amount();
    input.collect(amount, buyer)?;
    sync_native(input)?;
    let funded = input
        .as_associated_token_account(stake_info.key, sol.key)?
        .amount();

    // Jupiter RouteV2 exact-in, one Meteora DAMM v2 leg (100%, 0 -> 1).
    // Set the quoted output to the buyer's minimum with zero further slippage.
    // The caller cannot supply another route, token account, fee or program.
    let mut route = vec![187, 100, 250, 204, 49, 196, 175, 20];
    route.extend_from_slice(&args.sol_in);
    route.extend_from_slice(&args.min_godl_out);
    route.extend_from_slice(&[0; 6]);
    route.extend_from_slice(&1u32.to_le_bytes());
    route.extend_from_slice(&[108, 16, 39, 0, 1]);
    let infos: Vec<_> = [
        stake_info, input, output, sol, godl, token, token, jup, event, jup, damm, authority, pool,
        input, output, pool_godl, pool_sol, godl, sol, stake_info, token, token, damm, damm_event,
        damm, jup,
    ]
    .into_iter()
    .cloned()
    .collect();
    let metas = infos
        .iter()
        .map(|account| AccountMeta {
            pubkey: *account.key,
            is_signer: account.key == stake_info.key,
            is_writable: [input.key, output.key, pool.key, pool_godl.key, pool_sol.key]
                .contains(&account.key),
        })
        .collect();
    invoke_signed(
        &Instruction {
            program_id: JUPITER_PROGRAM,
            accounts: metas,
            data: route,
        },
        &infos,
        &godl_api::ID,
        seeds,
    )?;

    // Count only this fill, even if somebody pre-created and funded either ATA.
    let remaining = input
        .as_associated_token_account(stake_info.key, sol.key)?
        .amount();
    let tokens = output.as_associated_token_account(stake_info.key, godl.key)?;
    let bought = tokens
        .amount()
        .checked_sub(before)
        .ok_or(GodlError::BuyStakeFill)?;
    if funded.checked_sub(remaining) != Some(amount) || bought < minimum {
        return Err(GodlError::BuyStakeFill.into());
    }
    close_token_account_signed(input, buyer, stake_info, token, seeds)?;

    let treasury = treasury_info.as_account_mut::<Treasury>(&godl_api::ID)?;
    let stake = stake_info.as_account_mut::<StakeV2>(&godl_api::ID)?;
    *stake = StakeV2 {
        id,
        authority: *buyer.key,
        executor: *buyer.key,
        multiplier: BUY_STAKE_MULTIPLIER,
        lock_duration: BUY_STAKE_DURATION,
        created_at: clock.unix_timestamp,
        rewards_factor: treasury.stake_rewards_factor,
        weight_version: 1,
        ..StakeV2::zeroed()
    };
    stake.sync_stake_gold(vault)?;
    if stake.deposit(bought, &clock, treasury, &tokens)? != bought {
        return Err(GodlError::BuyStakeFill.into());
    }
    // Clients can quote the exact same swap with an unsigned simulation.
    set_return_data(&bought.to_le_bytes());
    Ok(())
}
