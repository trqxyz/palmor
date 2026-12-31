//! `<audio>` and `<video>`: `elements.js` controls the players of `palmor-media`.

use crate::natives::{Id, OrNull, natives};
use crate::runtime::Shared;
use crate::value::buffer_bytes;
use blitz_dom::node::RasterImageData;
use blitz_dom::{BaseDocument, NodeId};
use palmor_media::Player;
use rquickjs::{ArrayBuffer, Ctx, Function, Object, Result};
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Default)]
pub(crate) struct Players(HashMap<NodeId, Entry>);

struct Entry {
    player: Player,
    was_in_page: bool,
}

impl Players {
    /// The players, and whether each one is at its end
    pub fn changed(&self) -> Vec<(NodeId, bool)> {
        let players = self.0.iter();
        players
            .map(|(id, entry)| (*id, entry.player.info().ended))
            .collect()
    }

    /// Hand the pictures that are due to the page
    pub fn show(&mut self, doc: &mut BaseDocument) {
        self.0.retain(|id, entry| {
            let Some(node) = doc.get_node(*id) else {
                return false;
            };
            let in_page = node.flags.is_in_document();
            if entry.was_in_page && !in_page {
                entry.player.pause();
            }
            entry.was_in_page = in_page;
            if in_page && let Some(frame) = entry.player.take_frame() {
                let mut image = RasterImageData::new(frame.width, frame.height, frame.rgba);
                // Every pixel is opaque
                image.premultiplied = true;
                doc.set_element_pixels(*id, image);
            }
            true
        });
    }
}

pub(crate) fn table<'js>(ctx: &Ctx<'js>, shared: &Rc<Shared>, t: &Object<'js>) -> Result<()> {
    natives! { t, ctx, shared;
        // Returns what is wrong with the file
        mediaOpen = |s, id: Id, data: ArrayBuffer<'_>| {
            let (audible, wake) = s.host.media_waker();
            let opened = Player::open(buffer_bytes(&data).to_vec(), audible, wake);
            OrNull(match opened {
                Ok(player) => {
                    s.media.borrow_mut().0.insert(id.0, Entry { player, was_in_page: false });
                    None
                }
                Err(e) => Some(e),
            })
        };
        mediaClose = |s, id: Id| { s.media.borrow_mut().0.remove(&id.0); };
        mediaSet = |s, id: Id, name: String, value: f64| {
            let players = s.media.borrow();
            let Some(Entry { player, .. }) = players.0.get(&id.0) else { return };
            match &*name {
                "play" => player.play(),
                "pause" => player.pause(),
                "seek" => player.seek(value),
                "volume" => player.set_volume(value),
                "loop" => player.set_loop(value != 0.0),
                "rate" => player.set_rate(value),
                _ => {}
            }
        };
        mediaInfo = |s, id: Id| OrNull(s.media.borrow().0.get(&id.0).map(|entry| {
            let i = entry.player.info();
            vec![i.position, i.duration, f64::from(i.width), f64::from(i.height), f64::from(u8::from(i.ended))]
        }));
    }
    Ok(())
}
