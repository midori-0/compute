//! `link.*`: the computer's links to Link Cards, which the ROM program `link` shows and
//! changes.

use compute_lang::HostValue;
use compute_protocol::msg::{self, Value};

use super::{Args, CallResult, done};
use crate::computer::Computer;

/// `[linking_on, [card ids]]`.
pub(super) fn state(c: &Computer) -> CallResult {
    let cards = c
        .linked_cards
        .iter()
        .map(|&id| HostValue::Int(id))
        .collect();
    Ok(Some(HostValue::List(vec![
        HostValue::Bool(c.linking_on),
        HostValue::List(cards),
    ])))
}

/// Turns linking new cards on or off.
pub(super) async fn set(c: &mut Computer, a: Args<'_>) -> CallResult {
    let on = a.bool(0)?;
    c.linking_on = on;
    c.send(msg::LINK_SET, 0, Value::Bool(on).encode()).await;
    done()
}

/// Removes a card's link; returns whether it was linked.
pub(super) async fn remove(c: &mut Computer, a: Args<'_>) -> CallResult {
    let id = a.int(0)?;
    let Some(i) = c.linked_cards.iter().position(|&card| card == id) else {
        return Ok(Some(HostValue::Bool(false)));
    };
    c.linked_cards.remove(i);
    c.send(msg::LINK_REMOVE, 0, Value::Int(id).encode()).await;
    Ok(Some(HostValue::Bool(true)))
}
