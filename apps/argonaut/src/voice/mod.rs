use crate::{column::Column, hands::Hands};
use argonaut_ui::*;
use gpui::{prelude::*, *};
#[derive(Default)]
pub struct Ear {}
impl Ear {
    pub fn on(&self) -> bool {
        false
    }
    pub fn cancel(&mut self, _: &mut Context<Self>) {}
}
impl Column {
    pub fn voice_on(&self, _: &App) -> Option<bool> {
        None
    }
    pub fn mic(
        &mut self,
        _: bool,
        _: &Hands,
        _: &Look,
        _: &mut Context<Self>,
    ) -> Option<AnyElement> {
        None
    }
    pub fn voice(
        &mut self,
        _: f32,
        _: &Hands,
        _: &Look,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<AnyElement> {
        None
    }
    pub fn speak(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}
