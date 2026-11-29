//! Integrated-state initialization/seat/deposit/withdraw research ELF. Never deploy.
use hybrid_state::{hot_market_probe::HotMarket, StateError};
#[cfg(feature = "cu-hot-lazy")]
use hybrid_state::hot_market_probe::HotLazyMarket;
use pinocchio::{account::AccountView,address::Address,cpi::{Seed, Signer},error::ProgramError,ProgramResult};
use pinocchio_token::instructions::TransferChecked;
#[cfg(feature = "cu-hot-compact-cpi")]
use pinocchio_token::instructions::Transfer;
use solana_program::{pubkey::Pubkey,rent::Rent,sysvar::Sysvar};

fn map_state(e: StateError) -> ProgramError {
    match e {
        StateError::InvalidOwner => ProgramError::InvalidSeeds,
        StateError::Unauthorized => ProgramError::InsufficientFunds,
        _ => ProgramError::InvalidAccountData,
    }
}

fn initialize(program_id:&Address, accounts:&[AccountView], data:&[u8]) -> ProgramResult {
    let [market,base_mint,quote_mint,base,quote,authority,token]=accounts else {
        return Err(ProgramError::NotEnoughAccountKeys);
    };
    // A two-seat diagnostic cap bounds scratch allocations in the SBF
    // bump allocator. Wider native layouts are not on-chain enabled.
    let lazy=cfg!(feature="cu-hot-lazy")&&matches!(data,[47,5,1|2]);
    if data!=[47] && data!=[47,1] && data!=[47,2] && data!=[47,3] && data!=[47,4] && !lazy { return Err(ProgramError::InvalidInstructionData); }
    if !market.is_signer() { return Err(ProgramError::MissingRequiredSignature); }
    if !market.is_writable() || !market.owned_by(program_id) || token.address()!=&pinocchio_token::ID
        || accounts.iter().enumerate().any(|(i,a)| accounts[i+1..].iter().any(|b| a.address()==b.address()))
    { return Err(ProgramError::InvalidAccountData); }
    let pid=Pubkey::new_from_array(*program_id.as_array());
    let (expected,bump)=Pubkey::find_program_address(&[b"vault-authority",market.address().as_array()],&pid);
    if authority.address().as_array()!=&expected.to_bytes() { return Err(ProgramError::InvalidSeeds); }
    let mut decimals=[0;2];
    for (i,(mint,vault)) in [(base_mint,base),(quote_mint,quote)].into_iter().enumerate() {
        if !mint.owned_by(&pinocchio_token::ID) || !vault.owned_by(&pinocchio_token::ID) {
            return Err(ProgramError::IncorrectProgramId);
        }
        let m=mint.try_borrow()?;
        let v=vault.try_borrow()?;
        if m.len()!=82 || m[45]!=1 || !matches!(&m[0..4],[0,0,0,0]|[1,0,0,0])
            || !matches!(&m[46..50],[0,0,0,0]|[1,0,0,0])
            || v.len()!=165 || v[..32]!=*mint.address().as_array()
            || v[32..64]!=*authority.address().as_array() || v[64..72]!=[0;8]
            || v[72..76]!=[0;4] || v[108]!=1 || v[109..113]!=[0;4]
            || v[121..129]!=[0;8] || v[129..133]!=[0;4] {
            return Err(ProgramError::InvalidAccountData);
        }
        decimals[i]=m[44];
    }
    let rent=Rent::get().map_err(|e|ProgramError::from(u64::from(e)))?;
    if !rent.is_exempt(market.lamports(),market.data_len()) { return Err(ProgramError::InvalidAccountData); }
    let keys=[*market.address().as_array(),*base_mint.address().as_array(),*quote_mint.address().as_array(),
        *base.address().as_array(),*quote.address().as_array(),*authority.address().as_array()];
    let mut bytes=market.try_borrow_mut()?;
    #[cfg(feature = "cu-hot-lazy")]
    if lazy {
        return hybrid_state::hot_market_probe::initialize_lazy_market(&mut bytes,usize::from(data[2]),keys,bump,decimals).map_err(map_state);
    }
    if data==[47,4] {
        hybrid_state::hot_market_probe::initialize_multi_order(&mut bytes,keys,bump,decimals).map_err(map_state)
    } else if data==[47,3] {
        hybrid_state::hot_market_probe::initialize_multi_price(&mut bytes,keys,bump,decimals).map_err(map_state)
    } else if data==[47,2] {
        hybrid_state::hot_market_probe::initialize_two_sided(&mut bytes,keys,bump,decimals).map_err(map_state)
    } else if data.len()==2 {
        hybrid_state::hot_market_probe::initialize_trading(&mut bytes,keys,bump,decimals).map_err(map_state)
    } else {
        hybrid_state::hot_market_probe::initialize(&mut bytes,keys,bump,decimals).map_err(map_state)
    }
}

fn claim(program_id:&Address, accounts:&[AccountView], data:&[u8]) -> ProgramResult {
    let [market,maker]=accounts else { return Err(ProgramError::NotEnoughAccountKeys); };
    if data.len()!=3 { return Err(ProgramError::InvalidInstructionData); }
    if !maker.is_signer() { return Err(ProgramError::MissingRequiredSignature); }
    if !market.owned_by(program_id) || !market.is_writable() { return Err(ProgramError::InvalidAccountData); }
    let index=u16::from_le_bytes([data[1],data[2]]);
    let mut bytes=market.try_borrow_mut()?;
    #[cfg(feature = "cu-hot-lazy")]
    if bytes.get(296)==Some(&5){
        return load_lazy(&mut bytes,market.address())?.claim_seat(index,maker.address().as_array()).map_err(map_state);
    }
    HotMarket::load(&mut bytes,market.address().as_array()).map_err(map_state)?
        .claim_seat(index,maker.address().as_array()).map_err(map_state)
}

fn amount(account: &AccountView, mint: &[u8], owner: &[u8]) -> Result<u64, ProgramError> {
    if !account.owned_by(&pinocchio_token::ID) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let d = account.try_borrow()?;
    if d.len() != 165 || d[..32] != *mint || d[32..64] != *owner || d[108] != 1 {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(u64::from_le_bytes(d[64..72].try_into().map_err(|_| ProgramError::InvalidAccountData)?))
}

fn order(program_id:&Address,accounts:&[AccountView],data:&[u8])->ProgramResult {
    let [market,maker]=accounts else { return Err(ProgramError::NotEnoughAccountKeys); };
    if !maker.is_signer(){return Err(ProgramError::MissingRequiredSignature);}
    if !market.owned_by(program_id)||!market.is_writable(){return Err(ProgramError::InvalidAccountData);}
    if !matches!((data[0],data.len()),(6|8,51)|(7|9,19)){return Err(ProgramError::InvalidInstructionData);}
    let index=u16::from_le_bytes([data[1],data[2]]);
    let generation=u64::from_le_bytes(data[3..11].try_into().unwrap());
    let n=u64::from_le_bytes(data[11..19].try_into().unwrap());
    let mut bytes=market.try_borrow_mut()?;
    #[cfg(feature = "cu-hot-lazy")]
    if bytes.get(296)==Some(&5){
        let mut m=load_lazy(&mut bytes,market.address())?;
        let bid=matches!(data[0],8|9);
        return if matches!(data[0],6|8){
            let price=u128::from_le_bytes(data[19..35].try_into().unwrap());
            let sqrt=u128::from_le_bytes(data[35..51].try_into().unwrap());
            m.place(bid,index,generation,maker.address().as_array(),n,price,sqrt).map_err(map_state)
        }else{m.cancel(bid,index,generation,maker.address().as_array(),n).map_err(map_state)};
    }
    let mut m=HotMarket::load(&mut bytes,market.address().as_array()).map_err(map_state)?;
    if matches!(data[0],6|8) {
        let price=u128::from_le_bytes(data[19..35].try_into().unwrap());
        let sqrt=u128::from_le_bytes(data[35..51].try_into().unwrap());
        if data[0]==6 {m.place_ask(index,generation,maker.address().as_array(),n,price,sqrt).map_err(map_state)}
        else {m.place_bid(index,generation,maker.address().as_array(),n,price,sqrt).map_err(map_state)}
    } else if data[0]==7 {
        m.cancel_ask(index,generation,maker.address().as_array(),n).map_err(map_state)
    } else {
        m.cancel_bid(index,generation,maker.address().as_array(),n).map_err(map_state)
    }
}

fn trade(program_id:&Address,accounts:&[AccountView],data:&[u8])->ProgramResult {
    // The shorter ABI is explicitly opt-in and available only in the
    // research build. All market initialization and deposits retain
    // TransferChecked and the exact classic mint validation.
    let (market,taker,base,quote,taker_base,taker_quote,mints,authority,token)=match accounts {
        [m,t,b,q,tb,tq,bm,qm,a,p] => (m,t,b,q,tb,tq,Some((bm,qm)),a,p),
        #[cfg(feature = "cu-hot-compact-cpi")]
        [m,t,b,q,tb,tq,a,p] => (m,t,b,q,tb,tq,None,a,p),
        _ => return Err(ProgramError::NotEnoughAccountKeys),
    };
    if data.len()!=17{return Err(ProgramError::InvalidInstructionData);}
    if !taker.is_signer(){return Err(ProgramError::MissingRequiredSignature);}
    if !market.owned_by(program_id)||token.address()!=&pinocchio_token::ID
        || !market.is_writable() || accounts[2..6].iter().any(|a|!a.is_writable())
        || accounts.iter().enumerate().any(|(i,a)|accounts[i+1..].iter().any(|b|a.address()==b.address()))
    {return Err(ProgramError::InvalidAccountData);}
    let bid=data[0]==49;
    let fill=u64::from_le_bytes(data[1..9].try_into().unwrap());
    let limit=u64::from_le_bytes(data[9..17].try_into().unwrap());
    let (quote_in,floors,bump,decimals)={
        let mut bytes=market.try_borrow_mut()?;
        let mut m=HotMarket::load(&mut bytes,market.address().as_array()).map_err(map_state)?;
        if base.address().as_array()!=m.vault(0)||quote.address().as_array()!=m.vault(1)
            || mints.is_some_and(|(bm,qm)|bm.address().as_array()!=m.mint(0)||qm.address().as_array()!=m.mint(1))
            || authority.address().as_array()!=m.authority() || (mints.is_none()&&!m.is_trading()) {
            return Err(ProgramError::InvalidAccountData);
        }
        let balances=[amount(base,m.mint(0),m.authority())?,amount(quote,m.mint(1),m.authority())?];
        for (a,mint) in [(taker_base,m.mint(0)),(taker_quote,m.mint(1))] {
            if !a.owned_by(&pinocchio_token::ID){return Err(ProgramError::IncorrectProgramId);}
            let b=a.try_borrow()?;
            if b.len()!=165||b[..32]!=*mint||b[32..64]!=*taker.address().as_array()||b[108]==0 {
                return Err(ProgramError::InvalidAccountData);
            }
        }
        let (q,f)=if bid {m.execute_bid(fill,limit,balances)} else {m.execute_ask(fill,limit,balances)}.map_err(map_state)?;
        (q,f,m.authority_bump(),[m.decimals(0),m.decimals(1)])
    };
    let b=[bump];
    let seeds=[Seed::from(b"vault-authority".as_slice()),Seed::from(market.address().as_array().as_slice()),Seed::from(b.as_slice())];
    if let Some((base_mint,quote_mint))=mints {
        if bid {
            TransferChecked{from:taker_base,mint:base_mint,to:base,authority:taker,amount:fill,decimals:decimals[0]}.invoke()?;
            TransferChecked{from:quote,mint:quote_mint,to:taker_quote,authority,amount:quote_in,decimals:decimals[1]}.invoke_signed(&[Signer::from(&seeds)])?;
        } else {
            TransferChecked{from:taker_quote,mint:quote_mint,to:quote,authority:taker,amount:quote_in,decimals:decimals[1]}.invoke()?;
            TransferChecked{from:base,mint:base_mint,to:taker_base,authority,amount:fill,decimals:decimals[0]}.invoke_signed(&[Signer::from(&seeds)])?;
        }
    } else {
        // Classic SPL only: immutable mint decimals verified by signed
        // init; exact source/destination mint and owner checks above.
        // No Token-2022, unchecked casts or supplied authority bumps.
        #[cfg(feature = "cu-hot-compact-cpi")]
        {
            if bid {
                Transfer{from:taker_base,to:base,authority:taker,amount:fill}.invoke()?;
                Transfer{from:quote,to:taker_quote,authority,amount:quote_in}.invoke_signed(&[Signer::from(&seeds)])?;
            } else {
                Transfer{from:taker_quote,to:quote,authority:taker,amount:quote_in}.invoke()?;
                Transfer{from:base,to:taker_base,authority,amount:fill}.invoke_signed(&[Signer::from(&seeds)])?;
            }
        }
        #[cfg(not(feature = "cu-hot-compact-cpi"))]
        return Err(ProgramError::InvalidInstructionData);
    }
    let mut bytes=market.try_borrow_mut()?;
    let m=HotMarket::load(&mut bytes,market.address().as_array()).map_err(map_state)?;
    if amount(base,m.mint(0),m.authority())?<floors[0]||amount(quote,m.mint(1),m.authority())?<floors[1] {
        return Err(ProgramError::InsufficientFunds);
    }
    Ok(())
}

#[cfg(feature = "cu-hot-lazy")]
fn load_lazy<'a>(bytes:&'a mut [u8],market:&Address)->Result<HotLazyMarket<'a>,ProgramError>{
    // Reject wider layouts before any scratch allocation.
    if bytes.len()<320||!matches!(&bytes[12..14],[1,0]|[2,0]){return Err(ProgramError::InvalidAccountData);}
    HotLazyMarket::load(bytes,market.as_array()).map_err(map_state)
}

#[cfg(feature = "cu-hot-lazy")]
fn lazy_trade(program_id:&Address,accounts:&[AccountView],data:&[u8])->ProgramResult {
    // The shorter ABI is explicitly opt-in and available only in the
    // research build. All market initialization and deposits retain
    // TransferChecked and the exact classic mint validation.
    let (market,taker,base,quote,taker_base,taker_quote,mints,authority,token)=match accounts {
        [m,t,b,q,tb,tq,bm,qm,a,p] => (m,t,b,q,tb,tq,Some((bm,qm)),a,p),
        #[cfg(feature = "cu-hot-compact-cpi")]
        [m,t,b,q,tb,tq,a,p] => (m,t,b,q,tb,tq,None,a,p),
        _ => return Err(ProgramError::NotEnoughAccountKeys),
    };
    if data.len()!=17{return Err(ProgramError::InvalidInstructionData);}
    if !taker.is_signer(){return Err(ProgramError::MissingRequiredSignature);}
    if !market.owned_by(program_id)||token.address()!=&pinocchio_token::ID
        || !market.is_writable() || accounts[2..6].iter().any(|a|!a.is_writable())
        || accounts.iter().enumerate().any(|(i,a)|accounts[i+1..].iter().any(|b|a.address()==b.address()))
    {return Err(ProgramError::InvalidAccountData);}
    let bid=data[0]==51;
    let fill=u64::from_le_bytes(data[1..9].try_into().unwrap());
    let limit=u64::from_le_bytes(data[9..17].try_into().unwrap());
    let (quote_in,floors,bump,decimals)={
        let mut bytes=market.try_borrow_mut()?;
        let mut m=load_lazy(&mut bytes,market.address())?;
        if base.address().as_array()!=m.vault(0)||quote.address().as_array()!=m.vault(1)
            || mints.is_some_and(|(bm,qm)|bm.address().as_array()!=m.mint(0)||qm.address().as_array()!=m.mint(1))
            || authority.address().as_array()!=m.authority() {
            return Err(ProgramError::InvalidAccountData);
        }
        let balances=[amount(base,m.mint(0),m.authority())?,amount(quote,m.mint(1),m.authority())?];
        for (a,mint) in [(taker_base,m.mint(0)),(taker_quote,m.mint(1))] {
            if !a.owned_by(&pinocchio_token::ID){return Err(ProgramError::IncorrectProgramId);}
            let b=a.try_borrow()?;
            if b.len()!=165||b[..32]!=*mint||b[32..64]!=*taker.address().as_array()||b[108]==0 {
                return Err(ProgramError::InvalidAccountData);
            }
        }
        let (q,f,_ids)=m.execute(bid,fill,limit,balances).map_err(map_state)?;
        (q,f,m.authority_bump(),[m.decimals(0),m.decimals(1)])
    };
    let b=[bump];
    let seeds=[Seed::from(b"vault-authority".as_slice()),Seed::from(market.address().as_array().as_slice()),Seed::from(b.as_slice())];
    if let Some((base_mint,quote_mint))=mints {
        if bid {
            TransferChecked{from:taker_base,mint:base_mint,to:base,authority:taker,amount:fill,decimals:decimals[0]}.invoke()?;
            TransferChecked{from:quote,mint:quote_mint,to:taker_quote,authority,amount:quote_in,decimals:decimals[1]}.invoke_signed(&[Signer::from(&seeds)])?;
        } else {
            TransferChecked{from:taker_quote,mint:quote_mint,to:quote,authority:taker,amount:quote_in,decimals:decimals[1]}.invoke()?;
            TransferChecked{from:base,mint:base_mint,to:taker_base,authority,amount:fill,decimals:decimals[0]}.invoke_signed(&[Signer::from(&seeds)])?;
        }
    } else {
        // Classic SPL only: immutable mint decimals verified by signed
        // init; exact source/destination mint and owner checks above.
        // No Token-2022, unchecked casts or supplied authority bumps.
        #[cfg(feature = "cu-hot-compact-cpi")]
        {
            if bid {
                Transfer{from:taker_base,to:base,authority:taker,amount:fill}.invoke()?;
                Transfer{from:quote,to:taker_quote,authority,amount:quote_in}.invoke_signed(&[Signer::from(&seeds)])?;
            } else {
                Transfer{from:taker_quote,to:quote,authority:taker,amount:quote_in}.invoke()?;
                Transfer{from:base,to:taker_base,authority,amount:fill}.invoke_signed(&[Signer::from(&seeds)])?;
            }
        }
        #[cfg(not(feature = "cu-hot-compact-cpi"))]
        return Err(ProgramError::InvalidInstructionData);
    }
    let mut bytes=market.try_borrow_mut()?;
    let m=load_lazy(&mut bytes,market.address())?;
    if amount(base,m.mint(0),m.authority())?<floors[0]||amount(quote,m.mint(1),m.authority())?<floors[1] {
        return Err(ProgramError::InsufficientFunds);
    }
    Ok(())
}


#[cfg(feature = "cu-hot-lazy")]
fn lazy_collateral(program_id:&Address,accounts:&[AccountView],data:&[u8])->ProgramResult{
    if data.len() != 20 || !matches!(data[0],13|14|52) || data[1] > 1 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let (market,maker,base,quote,destination,mint,authority,token)=match accounts {
        [m,k,b,q,d,mi,a,t] => (m,k,b,q,d,Some(mi),a,t),
        #[cfg(feature = "cu-hot-compact-cpi")]
        [m,k,b,q,d,a,t] if data[0]!=13 => (m,k,b,q,d,None,a,t),
        _ => return Err(ProgramError::NotEnoughAccountKeys),
    };
    if !maker.is_signer() { return Err(ProgramError::MissingRequiredSignature); }
    if accounts.iter().enumerate().any(|(i,a)|accounts[i+1..].iter().any(|b|a.address()==b.address())){return Err(ProgramError::InvalidAccountData);}
    if !market.owned_by(program_id) || token.address() != &pinocchio_token::ID
        || !destination.owned_by(&pinocchio_token::ID) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let deposit = data[0]==13;
    let claim = data[0]==52;
    let asset = usize::from(data[1]);
    let vaults = [base,quote];
    let vault = vaults[asset];
    if !market.is_writable() || !vault.is_writable() || !destination.is_writable()
        || destination.address() == base.address() || destination.address() == quote.address() {
        return Err(ProgramError::InvalidAccountData);
    }
    let amount_out = u64::from_le_bytes(data[2..10].try_into().map_err(|_| ProgramError::InvalidInstructionData)?);
    if amount_out == 0 { return Err(ProgramError::InvalidInstructionData); }
    let index = u16::from_le_bytes(data[10..12].try_into().map_err(|_| ProgramError::InvalidInstructionData)?);
    let generation = u64::from_le_bytes(data[12..20].try_into().map_err(|_| ProgramError::InvalidInstructionData)?);
    let (bump, decimals, floors, amount_out) = {
        let mut bytes = market.try_borrow_mut()?;
        let mut state = load_lazy(&mut bytes,market.address())?;
        if base.address().as_array() != state.vault(0) || quote.address().as_array() != state.vault(1)
            || mint.is_some_and(|m|m.address().as_array()!=state.mint(asset))
            || authority.address().as_array() != state.authority()
 {
            return Err(ProgramError::InvalidAccountData);
        }
        // Preserve rejection order for signed seat/amount errors before CPI.

        {
            let d = destination.try_borrow()?;
            if d.len()!=165 || d[..32]!=*state.mint(asset) || d[32..64]!=*maker.address().as_array() || d[108]==0 {
                return Err(ProgramError::InvalidAccountData);
            }
        }
        let balances = [amount(base,state.mint(0),state.authority())?,amount(quote,state.mint(1),state.authority())?];
        let bump=state.authority_bump();
        let decimals=state.decimals(asset);
        // Stored binding is trusted only for this seeded research fixture.
        // CPI verifies signer seeds; no caller-provided bump is accepted.
        let (floors,payout)=if claim {
            let (actual,payout,floors)=state.claim(amount_out,index,generation,maker.address().as_array(),balances).map_err(map_state)?;
            if actual!=data[1]{return Err(ProgramError::InvalidAccountData);}
            (floors,payout)
        } else if deposit {
            (state.credit(data[1],index,generation,maker.address().as_array(),amount_out,balances).map_err(map_state)?,amount_out)
        } else {
            (state.debit(data[1],index,generation,maker.address().as_array(),amount_out,balances).map_err(map_state)?.floor_after,amount_out)
        };
        (bump,decimals,floors,payout)
    };
    let bump_seed=[bump];
    let seeds=[Seed::from(b"vault-authority".as_slice()),Seed::from(market.address().as_array().as_slice()),Seed::from(bump_seed.as_slice())];
    if let Some(mint)=mint {
        if deposit {
            TransferChecked {from:destination,mint,to:vault,authority:maker,amount:amount_out,decimals}.invoke()?;
        } else {
            TransferChecked {from:vault,mint,to:destination,authority,amount:amount_out,decimals}
                .invoke_signed(&[Signer::from(&seeds)])?;
        }
    } else {
        #[cfg(feature = "cu-hot-compact-cpi")]
        Transfer{from:vault,to:destination,authority,amount:amount_out}
            .invoke_signed(&[Signer::from(&seeds)])?;
        #[cfg(not(feature = "cu-hot-compact-cpi"))]
        return Err(ProgramError::InvalidInstructionData);
    }
    // Verify real post-CPI amounts, not simply projected arithmetic.
    let mut bytes=market.try_borrow_mut()?;
    let state=HotMarket::load(&mut bytes,market.address().as_array()).map_err(|_|ProgramError::InvalidAccountData)?;
    if amount(base,state.mint(0),state.authority())?<floors[0]
        || amount(quote,state.mint(1),state.authority())?<floors[1] {
        return Err(ProgramError::InsufficientFunds);
    }
    Ok(())
}

pub(super) fn execute(program_id: &Address, accounts: &[AccountView], data: &[u8]) -> ProgramResult {
    if *program_id.as_array() != super::ID.to_bytes() { return Err(ProgramError::IncorrectProgramId); }
    match data.first() {
        Some(47) => return initialize(program_id,accounts,data),
        Some(12) => return claim(program_id,accounts,data),
        Some(6|7|8|9) => return order(program_id,accounts,data),
        Some(48|49) => return trade(program_id,accounts,data),
        #[cfg(feature = "cu-hot-lazy")]
        Some(50|51) => return lazy_trade(program_id,accounts,data),
        #[cfg(feature = "cu-hot-lazy")]
        Some(52) => return lazy_collateral(program_id,accounts,data),
        _ => {}
    }
    #[cfg(feature = "cu-hot-lazy")]
    if matches!(data.first(),Some(13|14)){
        let market=accounts.first().ok_or(ProgramError::NotEnoughAccountKeys)?;
        let lazy={let bytes=market.try_borrow()?;bytes.get(296)==Some(&5)};
        if lazy{return lazy_collateral(program_id,accounts,data);}
    }
    if data.len() != 20 || !matches!(data[0],13|14) || data[1] > 1 {
        return Err(ProgramError::InvalidInstructionData);
    }
    let (market,maker,base,quote,destination,mint,authority,token)=match accounts {
        [m,k,b,q,d,mi,a,t] => (m,k,b,q,d,Some(mi),a,t),
        #[cfg(feature = "cu-hot-compact-cpi")]
        [m,k,b,q,d,a,t] if data[0]==14 => (m,k,b,q,d,None,a,t),
        _ => return Err(ProgramError::NotEnoughAccountKeys),
    };
    if !maker.is_signer() { return Err(ProgramError::MissingRequiredSignature); }
    if !market.owned_by(program_id) || token.address() != &pinocchio_token::ID
        || !destination.owned_by(&pinocchio_token::ID) {
        return Err(ProgramError::IncorrectProgramId);
    }
    let deposit = data[0]==13;
    let asset = usize::from(data[1]);
    let vaults = [base,quote];
    let vault = vaults[asset];
    if !market.is_writable() || !vault.is_writable() || !destination.is_writable()
        || destination.address() == base.address() || destination.address() == quote.address() {
        return Err(ProgramError::InvalidAccountData);
    }
    let amount_out = u64::from_le_bytes(data[2..10].try_into().map_err(|_| ProgramError::InvalidInstructionData)?);
    if amount_out == 0 { return Err(ProgramError::InvalidInstructionData); }
    let index = u16::from_le_bytes(data[10..12].try_into().map_err(|_| ProgramError::InvalidInstructionData)?);
    let generation = u64::from_le_bytes(data[12..20].try_into().map_err(|_| ProgramError::InvalidInstructionData)?);
    let (bump, decimals, floors) = {
        let mut bytes = market.try_borrow_mut()?;
        let mut state = HotMarket::load(&mut bytes,market.address().as_array()).map_err(|_| ProgramError::InvalidAccountData)?;
        if base.address().as_array() != state.vault(0) || quote.address().as_array() != state.vault(1)
            || mint.is_some_and(|m|m.address().as_array()!=state.mint(asset))
            || authority.address().as_array() != state.authority()
            || (mint.is_none()&&!state.is_trading()) {
            return Err(ProgramError::InvalidAccountData);
        }
        // Preserve rejection order for signed seat/amount errors before CPI.
        if !deposit { state.plan(data[1],index,generation,maker.address().as_array(),amount_out).map_err(map_state)?; }
        {
            let d = destination.try_borrow()?;
            if d.len()!=165 || d[..32]!=*state.mint(asset) || d[32..64]!=*maker.address().as_array() || d[108]==0 {
                return Err(ProgramError::InvalidAccountData);
            }
        }
        let balances = [amount(base,state.mint(0),state.authority())?,amount(quote,state.mint(1),state.authority())?];
        let bump=state.authority_bump();
        let decimals=state.decimals(asset);
        // Stored binding is trusted only for this seeded research fixture.
        // CPI verifies signer seeds; no caller-provided bump is accepted.
        let floors=if deposit {
            state.credit(data[1],index,generation,maker.address().as_array(),amount_out,balances).map_err(map_state)?
        } else {
            state.debit(data[1],index,generation,maker.address().as_array(),amount_out,balances).map_err(map_state)?.floor_after
        };
        (bump,decimals,floors)
    };
    let bump_seed=[bump];
    let seeds=[Seed::from(b"vault-authority".as_slice()),Seed::from(market.address().as_array().as_slice()),Seed::from(bump_seed.as_slice())];
    if let Some(mint)=mint {
        if deposit {
            TransferChecked {from:destination,mint,to:vault,authority:maker,amount:amount_out,decimals}.invoke()?;
        } else {
            TransferChecked {from:vault,mint,to:destination,authority,amount:amount_out,decimals}
                .invoke_signed(&[Signer::from(&seeds)])?;
        }
    } else {
        #[cfg(feature = "cu-hot-compact-cpi")]
        Transfer{from:vault,to:destination,authority,amount:amount_out}
            .invoke_signed(&[Signer::from(&seeds)])?;
        #[cfg(not(feature = "cu-hot-compact-cpi"))]
        return Err(ProgramError::InvalidInstructionData);
    }
    // Verify real post-CPI amounts, not simply projected arithmetic.
    let mut bytes=market.try_borrow_mut()?;
    let state=HotMarket::load(&mut bytes,market.address().as_array()).map_err(|_|ProgramError::InvalidAccountData)?;
    if amount(base,state.mint(0),state.authority())?<floors[0]
        || amount(quote,state.mint(1),state.authority())?<floors[1] {
        return Err(ProgramError::InsufficientFunds);
    }
    Ok(())
}
