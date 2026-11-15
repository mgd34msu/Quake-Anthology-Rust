// Shared Q1/Q2 model fixtures for q12 tests (byte-identical to the Bun oracle).

fn build_mdl() -> Vec<u8> {
    fn put_u32(buf: &mut Vec<u8>, v: u32) { buf.extend_from_slice(&v.to_le_bytes()); }
    fn put_i32(buf: &mut Vec<u8>, v: i32) { buf.extend_from_slice(&v.to_le_bytes()); }
    fn put_f32(buf: &mut Vec<u8>, v: f32) { buf.extend_from_slice(&v.to_le_bytes()); }
    fn put_bytes(buf: &mut Vec<u8>, bytes: &[u8]) { buf.extend_from_slice(bytes); }
    fn put_str(buf: &mut Vec<u8>, s: &str, n: usize) { let b = s.as_bytes(); let mut w = b.to_vec(); w.resize(n, 0); buf.extend_from_slice(&w); }
    let mut buf = Vec::new();
    put_u32(&mut buf, 0x4f50_4449);
    put_i32(&mut buf, 6);
    put_f32(&mut buf, 1.5); put_f32(&mut buf, 2.5); put_f32(&mut buf, 3.5);
    put_f32(&mut buf, -4.0); put_f32(&mut buf, -5.0); put_f32(&mut buf, -6.0);
    put_f32(&mut buf, 100.1);
    put_f32(&mut buf, 0.0); put_f32(&mut buf, 0.0); put_f32(&mut buf, 28.0);
    put_i32(&mut buf, 1); put_i32(&mut buf, 2); put_i32(&mut buf, 1);
    put_i32(&mut buf, 3); put_i32(&mut buf, 1); put_i32(&mut buf, 1);
    put_i32(&mut buf, 0); put_i32(&mut buf, 3); put_f32(&mut buf, 42.5);
    put_i32(&mut buf, 0); put_bytes(&mut buf, &[1, 2]);
    for v in [0, 1, 2, 0, 0, 1, 1, 0, 0] { put_i32(&mut buf, v); }
    put_i32(&mut buf, 1); put_i32(&mut buf, 0); put_i32(&mut buf, 1); put_i32(&mut buf, 2);
    put_i32(&mut buf, 1); put_i32(&mut buf, 2);
    put_bytes(&mut buf, &[1, 2, 3, 4, 5, 6, 7, 8]);
    put_f32(&mut buf, 0.5); put_f32(&mut buf, 1.25);
    put_bytes(&mut buf, &[3, 4, 5, 6, 7, 8, 9, 10]);
    put_str(&mut buf, "idle", 16);
    put_bytes(&mut buf, &[10, 20, 30, 5, 11, 21, 31, 6, 12, 22, 32, 7]);
    put_bytes(&mut buf, &[2, 3, 4, 5, 6, 7, 8, 9]);
    put_str(&mut buf, "walk", 16);
    put_bytes(&mut buf, &[0, 0, 0, 5, 1, 1, 1, 6, 2, 2, 2, 7]);
    buf
}

fn build_md2() -> Vec<u8> {
    fn put_u32(buf: &mut Vec<u8>, v: u32) { buf.extend_from_slice(&v.to_le_bytes()); }
    fn put_i32(buf: &mut Vec<u8>, v: i32) { buf.extend_from_slice(&v.to_le_bytes()); }
    fn put_f32(buf: &mut Vec<u8>, v: f32) { buf.extend_from_slice(&v.to_le_bytes()); }
    fn put_i16(buf: &mut Vec<u8>, v: i16) { buf.extend_from_slice(&v.to_le_bytes()); }
    fn put_bytes(buf: &mut Vec<u8>, bytes: &[u8]) { buf.extend_from_slice(bytes); }
    fn put_str(buf: &mut Vec<u8>, s: &str, n: usize) { let b = s.as_bytes(); let mut w = b.to_vec(); w.resize(n, 0); buf.extend_from_slice(&w); }
    let mut buf = Vec::new();
    put_u32(&mut buf, 0x3250_4449);
    put_i32(&mut buf, 8); put_i32(&mut buf, 8); put_i32(&mut buf, 8); put_i32(&mut buf, 52);
    put_i32(&mut buf, 1); put_i32(&mut buf, 3); put_i32(&mut buf, 3);
    put_i32(&mut buf, 1); put_i32(&mut buf, 11); put_i32(&mut buf, 1);
    for _ in 0..6 { put_i32(&mut buf, 0); }
    put_str(&mut buf, "baseq2/skin.pcx", 64);
    for v in [1i16, 2, 3, 4, 5, 6] { put_i16(&mut buf, v); }
    for v in [0u16, 1, 2, 0, 1, 2] { put_i16(&mut buf, v as i16); }
    let cmd_pos = buf.len();
    put_i32(&mut buf, 3); put_f32(&mut buf, 0.5); put_f32(&mut buf, 0.25);
    put_i32(&mut buf, 0); put_f32(&mut buf, 1.0); put_f32(&mut buf, 1.0);
    put_i32(&mut buf, 1); put_f32(&mut buf, 0.0); put_f32(&mut buf, 1.0);
    put_f32(&mut buf, 0.0); put_i32(&mut buf, 0);
    let frame_pos = buf.len();
    put_f32(&mut buf, 1.0); put_f32(&mut buf, 2.0); put_f32(&mut buf, 3.0);
    put_f32(&mut buf, -1.0); put_f32(&mut buf, -2.0); put_f32(&mut buf, -3.0);
    put_str(&mut buf, "idle", 16);
    put_bytes(&mut buf, &[7, 8, 9, 6, 1, 2, 3, 7, 0, 0, 0, 8]);
    let end = buf.len();
    let tri_pos = cmd_pos; // placeholder, correct below
    let _ = tri_pos;
    // Recompute the real offsets: skins=68, coords=132, triangles=144, commands=156, frames=end-? frames follow commands.
    let frames_off = cmd_pos + 11 * 4;
    buf[44..48].copy_from_slice(&68i32.to_le_bytes());
    buf[48..52].copy_from_slice(&132i32.to_le_bytes());
    buf[52..56].copy_from_slice(&144i32.to_le_bytes());
    buf[56..60].copy_from_slice(&(frames_off as i32).to_le_bytes());
    buf[60..64].copy_from_slice(&(cmd_pos as i32).to_le_bytes());
    buf[64..68].copy_from_slice(&(end as i32).to_le_bytes());
    let _ = frame_pos;
    buf
}

fn build_spr() -> Vec<u8> {
    fn put_u32(buf: &mut Vec<u8>, v: u32) { buf.extend_from_slice(&v.to_le_bytes()); }
    fn put_i32(buf: &mut Vec<u8>, v: i32) { buf.extend_from_slice(&v.to_le_bytes()); }
    fn put_f32(buf: &mut Vec<u8>, v: f32) { buf.extend_from_slice(&v.to_le_bytes()); }
    let mut buf = Vec::new();
    put_u32(&mut buf, 0x5053_4449);
    put_i32(&mut buf, 1); put_i32(&mut buf, 2); put_f32(&mut buf, 30.5);
    put_i32(&mut buf, 32); put_i32(&mut buf, 16); put_i32(&mut buf, 1);
    put_f32(&mut buf, 7.5); put_i32(&mut buf, 1);
    put_i32(&mut buf, 0); put_i32(&mut buf, 2); put_i32(&mut buf, 3);
    put_i32(&mut buf, 4); put_i32(&mut buf, 2);
    for i in 1u8..=8 { buf.push(i); }
    buf
}

fn build_sp2() -> Vec<u8> {
    fn put_u32(buf: &mut Vec<u8>, v: u32) { buf.extend_from_slice(&v.to_le_bytes()); }
    fn put_i32(buf: &mut Vec<u8>, v: i32) { buf.extend_from_slice(&v.to_le_bytes()); }
    fn put_str(buf: &mut Vec<u8>, s: &str, n: usize) { let b = s.as_bytes(); let mut w = b.to_vec(); w.resize(n, 0); buf.extend_from_slice(&w); }
    let mut buf = Vec::new();
    put_u32(&mut buf, 0x3253_4449);
    put_i32(&mut buf, 2);
    put_i32(&mut buf, 2);
    put_i32(&mut buf, 8); put_i32(&mut buf, 4); put_i32(&mut buf, 2); put_i32(&mut buf, 1);
    put_str(&mut buf, "image1", 64);
    put_i32(&mut buf, 16); put_i32(&mut buf, 8); put_i32(&mut buf, 0); put_i32(&mut buf, 0);
    put_str(&mut buf, "image2", 64);
    buf
}
