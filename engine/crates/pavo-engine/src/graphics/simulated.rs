//! [`SimulatedGpu`]: textures and meshes without a GPU, for tests of code that creates them.

use std::fmt;

use crate::error::Error;
use crate::graphics::image::DecodedImage;
use crate::graphics::scene3d::{MeshData, MeshHandle, MeshStatus, Object3d};
use crate::graphics::texture::{TextureHandle, texture_bytes, update_region};
use crate::resource::table::{ResourceTable, next_renderer_id};

/// Cạnh texture tối đa: giới hạn của một GPU thường gặp.
const MAX_SIDE: u32 = 8192;

/// **Experimental.** Gives out handles of textures and meshes by the rules of a real renderer, but draws nothing and keeps
/// no pixels: a test double for a host without a GPU.
///
/// A handle is valid until it is destroyed or the GPU is lost, and only for the value that made it. Sizes and regions are
/// checked as by a renderer whose textures have at most 8192 pixels on a side. There is no budget, and nothing fails later:
/// every mesh is [`MeshStatus::Ready`].
///
/// ```
/// use pavo_engine::Error;
/// use pavo_engine::graphics::{MeshData, SimulatedGpu};
///
/// let corners = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
/// let triangle = MeshData::new(corners, vec![[0.0, 0.0, 1.0]; 3], vec![0, 1, 2])?;
/// let mut gpu = SimulatedGpu::new();
/// let old = gpu.create_mesh(&triangle)?;
///
/// gpu.lose();
/// assert!(matches!(gpu.create_mesh(&triangle), Err(Error::DeviceLost(_))));
/// gpu.restore();
/// // The new GPU has none of the old meshes.
/// assert!(matches!(gpu.mesh_status(old), Err(Error::InvalidHandle(_))));
/// assert!(gpu.create_mesh(&triangle).is_ok());
/// # Ok::<(), pavo_engine::Error>(())
/// ```
pub struct SimulatedGpu {
    /// Kích thước của từng texture.
    textures: ResourceTable<(u32, u32)>,
    /// Lưới có toạ độ ảnh không.
    meshes: ResourceTable<bool>,
    lost: bool,
}

impl SimulatedGpu {
    /// A GPU without textures and meshes.
    pub fn new() -> Self {
        Self {
            textures: ResourceTable::new(next_renderer_id()),
            meshes: ResourceTable::new(next_renderer_id()),
            lost: false,
        }
    }

    /// Như `LostGpu` của cửa sổ: mất thì mọi lời gọi trừ huỷ là `DeviceLost`.
    fn alive(&self) -> Result<(), Error> {
        if self.lost {
            return Err(Error::DeviceLost("the simulated GPU is lost".into()));
        }
        Ok(())
    }

    /// Like `Context::create_texture`.
    ///
    /// # Errors
    /// [`Error::InvalidSize`] when a side is too long, [`Error::DeviceLost`] while the GPU is lost.
    pub fn create_texture(&mut self, image: &DecodedImage) -> Result<TextureHandle, Error> {
        self.alive()?;
        let size = (image.width(), image.height());
        texture_bytes(size.0, size.1, MAX_SIDE)?;
        Ok(TextureHandle::from_raw(self.textures.insert(size)?))
    }

    /// Like `Context::update_texture`. Only checks the call.
    ///
    /// # Errors
    /// [`Error::InvalidHandle`] when `texture` is dead, [`Error::InvalidSize`] when the image does not fit inside it,
    /// [`Error::DeviceLost`] while the GPU is lost.
    pub fn update_texture(
        &mut self,
        texture: TextureHandle,
        origin: (u32, u32),
        image: &DecodedImage,
    ) -> Result<(), Error> {
        self.alive()?;
        let size = *self.textures.get(texture.raw())?;
        update_region(size, origin, (image.width(), image.height())).map(drop)
    }

    /// Like `Context::destroy_texture`. While the GPU is lost it returns `Ok`: the texture is already gone.
    ///
    /// # Errors
    /// [`Error::InvalidHandle`] when `texture` is dead.
    pub fn destroy_texture(&mut self, texture: TextureHandle) -> Result<(), Error> {
        if self.lost {
            return Ok(());
        }
        self.textures.remove(texture.raw()).map(drop)
    }

    /// Like `Context::max_texture_dimension`: `None` while the GPU is lost.
    pub fn max_texture_dimension(&self) -> Option<u32> {
        (!self.lost).then_some(MAX_SIDE)
    }

    /// Like `Context::create_mesh`.
    ///
    /// # Errors
    /// [`Error::DeviceLost`] while the GPU is lost.
    pub fn create_mesh(&mut self, mesh: &MeshData) -> Result<MeshHandle, Error> {
        self.alive()?;
        let raw = self.meshes.insert(mesh.uvs().is_some())?;
        Ok(MeshHandle::from_raw(raw))
    }

    /// Like `Context::destroy_mesh`. While the GPU is lost it returns `Ok`: the mesh is already gone.
    ///
    /// # Errors
    /// [`Error::InvalidHandle`] when `mesh` is dead.
    pub fn destroy_mesh(&mut self, mesh: MeshHandle) -> Result<(), Error> {
        if self.lost {
            return Ok(());
        }
        self.meshes.remove(mesh.raw()).map(drop)
    }

    /// Like `Context::mesh_status`.
    ///
    /// # Errors
    /// [`Error::InvalidHandle`] when `mesh` is dead, [`Error::DeviceLost`] while the GPU is lost.
    pub fn mesh_status(&self, mesh: MeshHandle) -> Result<MeshStatus, Error> {
        self.alive()?;
        self.meshes.get(mesh.raw()).map(|_| MeshStatus::Ready)
    }

    /// Whether a renderer with these textures and meshes would draw `object`. When not, it would leave the object out and
    /// count it in [`Diagnostics::mesh_draws_skipped`](crate::Diagnostics::mesh_draws_skipped).
    pub fn draws(&self, object: &Object3d) -> bool {
        let mesh = self
            .alive()
            .and_then(|()| self.meshes.get(object.mesh.raw()));
        let Ok(&has_uvs) = mesh else {
            return false;
        };
        let image = object
            .texture
            .is_none_or(|image| has_uvs && self.textures.get(image.texture.raw()).is_ok());
        image && object.model().is_some()
    }

    /// The number of meshes that were created and not destroyed. None while the GPU is lost.
    pub fn live_meshes(&self) -> usize {
        if self.lost { 0 } else { self.meshes.len() }
    }

    /// The number of textures that were created and not destroyed. None while the GPU is lost.
    pub fn live_textures(&self) -> usize {
        if self.lost { 0 } else { self.textures.len() }
    }

    /// Loses the GPU, with every texture and mesh.
    pub fn lose(&mut self) {
        self.lost = true;
    }

    /// Puts a new GPU without textures and meshes in the place of a lost one: every earlier handle is invalid. Does nothing
    /// when the GPU was not lost.
    pub fn restore(&mut self) {
        if self.lost {
            *self = Self::new();
        }
    }
}

impl Default for SimulatedGpu {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for SimulatedGpu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SimulatedGpu")
            .field("textures", &self.live_textures())
            .field("meshes", &self.live_meshes())
            .field("lost", &self.lost)
            .finish()
    }
}
