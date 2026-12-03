pub(crate) mod chrome;
pub(crate) mod confirm;
pub(crate) mod input;
pub(crate) mod list_page;
pub(crate) mod load;
pub(crate) mod menu;
pub(crate) mod tabs;
pub(crate) mod text_view;
pub(crate) mod theme;

#[cfg(test)]
pub(crate) mod testing;

pub(crate) use chrome::draw;
