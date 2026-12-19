use godl_api::prelude::*;
use solana_program::{program::set_return_data, rent::Rent, system_instruction};
use spl_associated_token_account::get_associated_token_address;
use steel::*;

/// Create the position at its already-derived address. Same steps as steel's
/// `create_program_account`, which would derive the address two more times.
fn create_stake_account<'info>(
    stake: &AccountInfo<'info>,
    system: &AccountInfo<'info>,
    payer: &AccountInfo<'info>,
    seeds: &[&[u8]],
    bump: u8,
) -> ProgramResult {
    let space = 8 + std::mem::size_of::<StakeV2>();
    let rent = Rent::get()?.minimum_balance(space);
    let bump = [bump];
    let mut signer = seeds.to_vec();
    signer.push(&bump);
    if stake.lamports() == 0 {
        solana_program::program::invoke_signed(
            &system_instruction::create_account(
                payer.key,
                stake.key,
                rent,
                space as u64,
                &godl_api::ID,
            ),
            &[payer.clone(), stake.clone(), system.clone()],
            &[&signer],
        )?;
    } else {
        // Someone sent lamports to the address first. Cover the rest of the rent, then
        // allocate and assign.
        let missing = rent.saturating_sub(stake.lamports());
        if missing > 0 {
            solana_program::program::invoke(
                &system_instruction::transfer(payer.key, stake.key, missing),
                &[payer.clone(), stake.clone(), system.clone()],
            )?;
        }
        solana_program::program::invoke_signed(
            &system_instruction::allocate(stake.key, space as u64),
            &[stake.clone(), system.clone()],
            &[&signer],
        )?;
        solana_program::program::invoke_signed(
            &system_instruction::assign(stake.key, &godl_api::ID),
            &[stake.clone(), system.clone()],
            &[&signer],
        )?;
    }
    stake.try_borrow_mut_data()?[0] = StakeV2::discriminator();
    Ok(())
}

/// One of the position's two token accounts, checked by content. Its address is fixed
/// once, when it is created or matched against the derivation, so later reads only
/// confirm that it still belongs to the position.
fn position_tokens(
    info: &AccountInfo<'_>,
    stake: &Pubkey,
    mint: &Pubkey,
) -> Result<TokenAccount, ProgramError> {
    let tokens = info.as_token_account()?;
    if tokens.owner() != *stake || tokens.mint() != *mint {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(tokens)
}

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
    // Every address derivation is charged per bump attempt, so the cost of this
    // instruction depends on the buyer's addresses. Derive the position once and reuse
    // its bump for the creation and both signed calls.
    let seeds: &[&[u8]] = &[STAKE_V2, buyer.key.as_ref(), &args.stake_id];
    let (stake_address, bump) = Pubkey::find_program_address(seeds, &godl_api::ID);
    stake_info.is_writable()?.has_address(&stake_address)?;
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

    create_stake_account(stake_info, system, buyer, seeds, bump)?;
    for (ata, mint) in [(input, sol), (output, godl)] {
        if ata.is_writable()?.data_is_empty() {
            // The associated token program derives and checks the address itself.
            create_associated_token_account(
                buyer, stake_info, ata, mint, system, token, associated,
            )?;
        } else {
            ata.has_address(&get_associated_token_address(stake_info.key, mint.key))?;
        }
    }
    let before = position_tokens(output, stake_info.key, godl.key)?.amount();
    input.collect(amount, buyer)?;
    sync_native(input)?;
    let funded = position_tokens(input, stake_info.key, sol.key)?.amount();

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
    invoke_signed_with_bump(
        &Instruction {
            program_id: JUPITER_PROGRAM,
            accounts: metas,
            data: route,
        },
        &infos,
        seeds,
        bump,
    )?;

    // Count only this fill, even if somebody pre-created and funded either ATA.
    let remaining = position_tokens(input, stake_info.key, sol.key)?.amount();
    let tokens = position_tokens(output, stake_info.key, godl.key)?;
    let bought = tokens
        .amount()
        .checked_sub(before)
        .ok_or(GodlError::BuyStakeFill)?;
    if funded.checked_sub(remaining) != Some(amount) || bought < minimum {
        return Err(GodlError::BuyStakeFill.into());
    }
    // The position signed the route. It may only have moved balances: the vault that
    // holds the stake must come back with the position as its sole authority.
    if tokens.delegate().is_some() || tokens.close_authority().is_some() {
        return Err(GodlError::BuyStakeFill.into());
    }
    close_token_account_signed_with_bump(input, buyer, stake_info, token, seeds, bump)?;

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
