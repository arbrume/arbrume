// Copyright (c) 2026 Arches Research Group (MIT, see THIRD_PARTY.md). Ported from GPUEcosys.
//! Time of the passes on the device (`gpu-timer.h`): a timestamp at the beginning and at
//! the end of each compute pass, resolved into a buffer year after year and read only
//! when the timings are collected, so that measuring does not stall the simulation.

use crate::ecosystem_simulation::{PASS_COUNT, Pass, PassTimes};
use crate::gpu::gpu_texture::read_buffer;

/// Years the resolve buffer holds before it must be read.
const CAPACITY: u64 = 4096;
/// Bytes a year takes in the resolve buffer: its timestamps, padded to the alignment of a
/// resolve.
const YEAR_BYTES: u64 = wgpu::QUERY_RESOLVE_BUFFER_ALIGNMENT;

/// Timestamp queries of the passes.
#[derive(Debug)]
pub struct GpuTimer {
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    readable: wgpu::Buffer,
    period: f64,
    pending: u64,
    history: Vec<PassTimes>,
    /// Timestamps a year takes in the resolve buffer.
    stride: usize,
}

impl GpuTimer {
    /// A timer for a device with timestamp queries.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let buffer = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: CAPACITY * YEAR_BYTES,
                usage,
                mapped_at_creation: false,
            })
        };
        let resolve = wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC;
        Self {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("pass timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count: 2 * PASS_COUNT as u32,
            }),
            resolved: buffer("timestamps", resolve),
            readable: buffer(
                "timestamps readback",
                wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            ),
            period: f64::from(queue.get_timestamp_period()),
            pending: 0,
            history: Vec::new(),
            stride: YEAR_BYTES as usize / 8,
        }
    }

    /// The timestamp writes of the compute pass of `pass` (`Begin` and `End`).
    #[must_use]
    pub fn writes(&self, pass: Pass) -> wgpu::ComputePassTimestampWrites<'_> {
        wgpu::ComputePassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: Some(2 * pass as u32),
            end_of_pass_write_index: Some(2 * pass as u32 + 1),
        }
    }

    /// Resolves the timestamps of the year `encoder` holds. `true` when the buffer is full
    /// and [`Self::flush`] must run after the submission.
    pub fn end_year(&mut self, encoder: &mut wgpu::CommandEncoder) -> bool {
        let offset = self.pending * YEAR_BYTES;
        encoder.resolve_query_set(
            &self.queries,
            0..2 * PASS_COUNT as u32,
            &self.resolved,
            offset,
        );
        self.pending += 1;
        self.pending == CAPACITY
    }

    /// Reads the resolved years into the history (`Flush`); blocks until the device is done.
    ///
    /// # Errors
    /// The message of the device when the readback failed.
    pub fn flush(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<(), String> {
        if self.pending == 0 {
            return Ok(());
        }
        let size = self.pending * YEAR_BYTES;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_buffer_to_buffer(&self.resolved, 0, &self.readable, 0, size);
        queue.submit([encoder.finish()]);
        let bytes = read_buffer(device, &self.readable)?;
        let stamps: Vec<u64> = bytemuck::pod_collect_to_vec(&bytes[..size as usize]);
        for year in stamps.chunks_exact(self.stride) {
            let ticks = |p: usize| year[2 * p + 1].saturating_sub(year[2 * p]);
            let nanoseconds = |p: usize| (ticks(p) as f64 * self.period) as u64;
            self.history.push(std::array::from_fn(nanoseconds));
        }
        self.pending = 0;
        Ok(())
    }

    /// The years read so far, removed from the timer (`History`).
    pub fn take_history(&mut self) -> Vec<PassTimes> {
        std::mem::take(&mut self.history)
    }
}
