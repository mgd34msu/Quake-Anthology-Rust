// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 adaptive Huffman (`Huff_Compress`).
//! Port of `src/network/q3/huffman.ts` (itself a port of id
//! Software's `code/qcommon/huffman.c` and `msg.c`).
//!
//! The sibling-property tree trains on every symbol; packet
//! messages use a frozen codec trained once from `msg_hData`.

pub const NYT: u16 = 256;
pub const INTERNAL: u16 = 257;

#[derive(Clone, Copy, Debug)]
struct Block {
    leader: usize,
}

#[derive(Clone, Copy, Debug)]
struct Node {
    symbol: u16,
    weight: u32,
    left: Option<usize>,
    right: Option<usize>,
    parent: Option<usize>,
    next: Option<usize>,
    prev: Option<usize>,
    block: usize,
}

impl Node {
    fn new(nodes: &mut Vec<Node>, blocks: &mut Vec<Block>, symbol: u16, weight: u32) -> usize {
        let index = nodes.len();
        blocks.push(Block { leader: index });
        nodes.push(Node {
            symbol,
            weight,
            left: None,
            right: None,
            parent: None,
            next: None,
            prev: None,
            block: blocks.len() - 1,
        });
        index
    }
}

/// Adaptive sibling-property Huffman tree.
pub struct HuffmanTree {
    nodes: Vec<Node>,
    blocks: Vec<Block>,
    root: usize,
    nyt: usize,
    symbols: [Option<usize>; 258],
}

impl HuffmanTree {
    pub fn new() -> Self {
        let mut nodes = Vec::new();
        let mut blocks = Vec::new();
        let nyt = Node::new(&mut nodes, &mut blocks, NYT, 0);
        let mut symbols = [None; 258];
        symbols[NYT as usize] = Some(nyt);
        HuffmanTree {
            nodes,
            blocks,
            root: nyt,
            nyt,
            symbols,
        }
    }

    pub fn add_reference(&mut self, symbol: u8) {
        if let Some(existing) = self.symbols[symbol as usize] {
            self.increment(Some(existing));
            return;
        }
        let leaf = Node::new(&mut self.nodes, &mut self.blocks, symbol as u16, 1);
        let branch = Node::new(&mut self.nodes, &mut self.blocks, INTERNAL, 1);
        self.nodes[branch].next = self.nodes[self.nyt].next;
        if let Some(next) = self.nodes[branch].next {
            self.nodes[next].prev = Some(branch);
            if self.nodes[next].weight == 1 {
                self.nodes[branch].block = self.nodes[next].block;
            }
        }
        self.nodes[self.nyt].next = Some(branch);
        self.nodes[branch].prev = Some(self.nyt);
        self.nodes[leaf].next = Some(branch);
        self.nodes[branch].prev = Some(leaf);
        self.nodes[leaf].block = self.nodes[branch].block;
        self.nodes[self.nyt].next = Some(leaf);
        self.nodes[leaf].prev = Some(self.nyt);

        let parent = self.nodes[self.nyt].parent;
        match parent {
            None => self.root = branch,
            Some(p) if self.nodes[p].left == Some(self.nyt) => self.nodes[p].left = Some(branch),
            Some(p) => self.nodes[p].right = Some(branch),
        }
        self.nodes[branch].right = Some(leaf);
        self.nodes[branch].left = Some(self.nyt);
        self.nodes[branch].parent = parent;
        self.nodes[self.nyt].parent = Some(branch);
        self.nodes[leaf].parent = Some(branch);
        self.symbols[symbol as usize] = Some(leaf);
        self.increment(parent);
    }

    pub fn encode_symbol(&self, symbol: u8, put_bit: &mut impl FnMut(u8)) {
        match self.symbols[symbol as usize] {
            None => {
                self.send(self.nyt, put_bit);
                let mut shift = 7;
                while shift >= 0 {
                    put_bit((symbol >> shift) & 1);
                    shift -= 1;
                }
            }
            Some(node) => self.send(node, put_bit),
        }
    }

    pub fn decode_prefix(&self, get_bit: &mut impl FnMut() -> u8) -> Result<u16, String> {
        let mut node = self.root;
        while self.nodes[node].symbol == INTERNAL {
            let next = if get_bit() == 0 {
                self.nodes[node].left
            } else {
                self.nodes[node].right
            };
            node = next.ok_or_else(|| "Invalid Huffman tree".to_string())?;
        }
        Ok(self.nodes[node].symbol)
    }

    pub fn decode_symbol(&self, get_bit: &mut impl FnMut() -> u8) -> Result<u8, String> {
        let prefix = self.decode_prefix(get_bit)?;
        if prefix != NYT {
            return Ok(prefix as u8);
        }
        let mut symbol = 0u16;
        for _ in 0..8 {
            symbol = (symbol << 1) | get_bit() as u16;
        }
        Ok(symbol as u8)
    }

    fn send(&self, node: usize, put_bit: &mut impl FnMut(u8)) {
        if self.nodes[node].parent.is_none() {
            return;
        }
        let parent = self.nodes[node].parent.unwrap();
        self.send(parent, put_bit);
        put_bit(if self.nodes[parent].right == Some(node) {
            1
        } else {
            0
        });
    }

    fn swap_tree(&mut self, a: usize, b: usize) {
        let ap = self.nodes[a].parent;
        let bp = self.nodes[b].parent;
        match ap {
            None => self.root = b,
            Some(p) if self.nodes[p].left == Some(a) => self.nodes[p].left = Some(b),
            Some(p) => self.nodes[p].right = Some(b),
        }
        match bp {
            None => self.root = a,
            Some(p) if self.nodes[p].left == Some(b) => self.nodes[p].left = Some(a),
            Some(p) => self.nodes[p].right = Some(a),
        }
        self.nodes[a].parent = bp;
        self.nodes[b].parent = ap;
    }

    fn swap_list(&mut self, a: usize, b: usize) {
        let next = self.nodes[a].next;
        self.nodes[a].next = self.nodes[b].next;
        self.nodes[b].next = next;
        let prev = self.nodes[a].prev;
        self.nodes[a].prev = self.nodes[b].prev;
        self.nodes[b].prev = prev;
        if self.nodes[a].next == Some(a) {
            self.nodes[a].next = Some(b);
        }
        if self.nodes[b].next == Some(b) {
            self.nodes[b].next = Some(a);
        }
        if let Some(next) = self.nodes[a].next {
            self.nodes[next].prev = Some(a);
        }
        if let Some(next) = self.nodes[b].next {
            self.nodes[next].prev = Some(b);
        }
        if let Some(prev) = self.nodes[a].prev {
            self.nodes[prev].next = Some(a);
        }
        if let Some(prev) = self.nodes[b].prev {
            self.nodes[prev].next = Some(b);
        }
    }

    fn increment(&mut self, node: Option<usize>) {
        let Some(index) = node else {
            return;
        };
        if let Some(next) = self.nodes[index].next {
            if self.nodes[next].weight == self.nodes[index].weight {
                let leader = self.blocks[self.nodes[index].block].leader;
                if leader != self.nodes[index].parent.unwrap_or(usize::MAX) {
                    self.swap_tree(leader, index);
                }
                self.swap_list(leader, index);
            }
        }
        if let Some(prev) = self.nodes[index].prev {
            if self.nodes[prev].weight == self.nodes[index].weight {
                let block = self.nodes[index].block;
                self.blocks[block].leader = prev;
            }
        }
        self.nodes[index].weight += 1;
        if let Some(next) = self.nodes[index].next {
            if self.nodes[next].weight == self.nodes[index].weight {
                let block = self.nodes[next].block;
                self.nodes[index].block = block;
            } else {
                let fresh = self.blocks.len();
                self.blocks.push(Block { leader: index });
                self.nodes[index].block = fresh;
            }
        } else {
            let fresh = self.blocks.len();
            self.blocks.push(Block { leader: index });
            self.nodes[index].block = fresh;
        }
        if let Some(parent) = self.nodes[index].parent {
            self.increment(Some(parent));
            if self.nodes[index].prev == Some(parent) {
                self.swap_list(index, parent);
                let block = self.nodes[index].block;
                if self.blocks[block].leader == index {
                    self.blocks[block].leader = parent;
                }
            }
        }
    }
}

// msg_hData, in symbol order. Training order participates in
// equal-weight tie breaking.
const MESSAGE_COUNTS: [u32; 256] = [
    250315, 41193, 6292, 7106, 3730, 3750, 6110, 23283, 33317, 6950, 7838, 9714, 9257, 17259, 3949,
    1778, 8288, 1604, 1590, 1663, 1100, 1213, 1238, 1134, 1749, 1059, 1246, 1149, 1273, 4486, 2805,
    3472, 21819, 1159, 1670, 1066, 1043, 1012, 1053, 1070, 1726, 888, 1180, 850, 960, 780, 1752,
    3296, 10630, 4514, 5881, 2685, 4650, 3837, 2093, 1867, 2584, 1949, 1972, 940, 1134, 1788, 1670,
    1206, 5719, 6128, 7222, 6654, 3710, 3795, 1492, 1524, 2215, 1140, 1355, 971, 2180, 1248, 1328,
    1195, 1770, 1078, 1264, 1266, 1168, 965, 1155, 1186, 1347, 1228, 1529, 1600, 2617, 2048, 2546,
    3275, 2410, 3585, 2504, 2800, 2675, 6146, 3663, 2840, 14253, 3164, 2221, 1687, 3208, 2739,
    3512, 4796, 4091, 3515, 5288, 4016, 7937, 6031, 5360, 3924, 4892, 3743, 4566, 4807, 5852, 6400,
    6225, 8291, 23243, 7838, 7073, 8935, 5437, 4483, 3641, 5256, 5312, 5328, 5370, 3492, 2458,
    1694, 1821, 2121, 1916, 1149, 1516, 1367, 1236, 1029, 1258, 1104, 1245, 1006, 1149, 1025, 1241,
    952, 1287, 997, 1713, 1009, 1187, 879, 1099, 929, 1078, 951, 1656, 930, 1153, 1030, 1262, 1062,
    1214, 1060, 1621, 930, 1106, 912, 1034, 892, 1158, 990, 1175, 850, 1121, 903, 1087, 920, 1144,
    1056, 3462, 2240, 4397, 12136, 7758, 1345, 1307, 3278, 1950, 886, 1023, 1112, 1077, 1042, 1061,
    1071, 1484, 1001, 1096, 915, 1052, 995, 1070, 876, 1111, 851, 1059, 805, 1112, 923, 1103, 817,
    1899, 1872, 976, 841, 1127, 956, 1159, 950, 7791, 954, 1289, 933, 1127, 3207, 1020, 927, 1355,
    768, 1040, 745, 952, 805, 1073, 740, 1013, 805, 1008, 796, 996, 1057, 11457, 13504,
];

/// Shared frozen message codec: never updates after training.
pub struct MessageHuffman {
    tree: HuffmanTree,
}

impl MessageHuffman {
    fn trained() -> Self {
        let mut tree = HuffmanTree::new();
        for (symbol, &count) in MESSAGE_COUNTS.iter().enumerate() {
            for _ in 0..count {
                tree.add_reference(symbol as u8);
            }
        }
        MessageHuffman { tree }
    }

    pub fn encode_symbol(&self, symbol: u8, put_bit: &mut impl FnMut(u8)) {
        self.tree.encode_symbol(symbol, put_bit);
    }

    pub fn decode_symbol(&self, get_bit: &mut impl FnMut() -> u8) -> Result<u8, String> {
        let prefix = self.tree.decode_prefix(get_bit)?;
        if prefix > 255 {
            return Err("Invalid Huffman tree".to_string());
        }
        Ok(prefix as u8)
    }
}

static MESSAGE_CODEC: std::sync::OnceLock<MessageHuffman> = std::sync::OnceLock::new();

/// Shared immutable codec (`createMessageHuffman`).
pub fn create_message_huffman() -> &'static MessageHuffman {
    MESSAGE_CODEC.get_or_init(MessageHuffman::trained)
}

/// `compressAdaptive`: big-endian u16 length header + LSB-first bits.
pub fn compress_adaptive(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.is_empty() {
        return Ok(Vec::new());
    }
    if data.len() > 65535 {
        return Err("Adaptive Huffman length exceeds 16 bits".to_string());
    }
    let mut output = vec![0u8; 2 + data.len() * 33 + 1];
    output[0] = (data.len() >> 8) as u8;
    output[1] = (data.len() & 0xff) as u8;
    let mut position = 16usize;
    let mut tree = HuffmanTree::new();
    for &symbol in data {
        let mut put_bit = |bit: u8| {
            let offset = position >> 3;
            output[offset] |= bit << (position & 7);
            position += 1;
        };
        tree.encode_symbol(symbol, &mut put_bit);
        tree.add_reference(symbol);
    }
    output.truncate((position >> 3) + 1);
    Ok(output)
}

/// `decompressAdaptive` with the default 16384 limit.
pub fn decompress_adaptive(data: &[u8]) -> Result<Vec<u8>, String> {
    decompress_adaptive_with_limit(data, 16384)
}

/// `decompressAdaptive(data, maxLength)`.
pub fn decompress_adaptive_with_limit(data: &[u8], max_length: usize) -> Result<Vec<u8>, String> {
    if data.is_empty() {
        return Ok(Vec::new());
    }
    if data.len() < 2 {
        return Err("Truncated Huffman length".to_string());
    }
    let length = ((data[0] as usize) << 8 | data[1] as usize).min(max_length);
    let mut position = 16usize;
    let mut tree = HuffmanTree::new();
    let mut output = Vec::with_capacity(length);
    for _ in 0..length {
        let mut truncated = false;
        let symbol = {
            let mut get_bit = || -> u8 {
                if position >= data.len() * 8 {
                    truncated = true;
                    return 0;
                }
                let value = (data[position >> 3] >> (position & 7)) & 1;
                position += 1;
                value
            };
            tree.decode_symbol(&mut get_bit)?
        };
        if truncated {
            return Err("Truncated Huffman symbol".to_string());
        }
        output.push(symbol);
        tree.add_reference(symbol);
    }
    Ok(output)
}

fn hex_bytes(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn golden_vectors_match_ts() {
        // `a`
        assert_eq!(hex_bytes(&compress_adaptive(b"a").unwrap()), "00018600");
        assert_eq!(decompress_adaptive(&unhex("00018600")).unwrap(), b"a");
        // hello
        assert_eq!(
            hex_bytes(&compress_adaptive(b"hello").unwrap()),
            "0005164cb169ec01"
        );
        assert_eq!(
            decompress_adaptive(&unhex("0005164cb169ec01")).unwrap(),
            b"hello"
        );
        // zeros x8
        assert_eq!(
            hex_bytes(&compress_adaptive(&[0u8; 8]).unwrap()),
            "0008007f"
        );
        // "Hello, Quake World! Hello, Quake World!" (38 bytes)
        let text = b"Hello, Quake World! Hello, Quake World!";
        assert_eq!(
            hex_bytes(&compress_adaptive(text).unwrap()),
            "0027124cb169ec87260844115c8fe1b00e8b7a09a7039385d0e26d5fde398b4968bd27"
        );
        assert_eq!(
            decompress_adaptive(&unhex(
                "0027124cb169ec87260844115c8fe1b00e8b7a09a7039385d0e26d5fde398b4968bd27"
            ))
            .unwrap(),
            text
        );
    }

    #[test]
    fn range256_golden_matches_ts() {
        let data: Vec<u8> = (0..=255).collect();
        let compressed = compress_adaptive(&data).unwrap();
        assert_eq!(compressed.len(), 514);
        // Full stream generated by the TS oracle (bun + huffman.ts).
        assert_eq!(hex_bytes(&compressed), "01000000010a30400634c0041c200ee4802ad001c6c00a38020f101ec40369411e501ad4022d410f301c4c034bc11670185c020fc107083e840fa20bf1816443ba209b900f283a940daa0a758126439ba08bd007183c8c0e260bb38145c3aa6093b00b38389c0c2e0a378107c38be083f003047e043f845e841f446e442fc44ec40f24762437a456a41764666427e446e407147a143b945a941b546a542bd44ad40b34723433b452b41374627423f442f4030c7c0c3d8c5c8c1d4c6c4c2dcc4ccc0d2c742c35ac54ac156c646c25ec44ec051c781c399c589c195c685c29dc48dc093c703c31bc50bc117c607c21fc40fc0102fe04fe08fa12fc21e44de88bb027e10f22ee44de88ba127d21e64cec89b823f10712f624ee48da92bc21654dea8ab425e90b32e664cec89a923d21674cee88bc21f9030afa14f628ea52dca1a44d698bb226e50d2aea54d6a8aa525da1a64c6d89ba22f5051af234e668cad29ca1254d6b8ab624ed093ae274c6e88ad21da1274c6f88be20fd0106fc0cfa18f232ec61c4cda88b3127e30e26ec4cda98b2326d61c6ccac893923f30616f42cea58d2b2ac6145cdaa8a3525eb0a36e46ccad892b22d6147ccae883d21fb020ef81cf238e272cce184cd298b3326e70c2ee85cd2b8a2724de186cc2d893b22f7041ef03ce278c2f28ce105cd2b8a3724ef083ee07cc2f882f20de107cc2f883f20ff00");
        assert_eq!(decompress_adaptive(&compressed).unwrap(), data);
    }

    #[test]
    fn round_trip_varied() {
        let cases: Vec<Vec<u8>> = vec![
            vec![],
            vec![7],
            (0..1000u32).map(|i| (i * 37 % 256) as u8).collect(),
            b"the quick brown fox jumps over the lazy dog".repeat(4),
        ];
        for data in &cases {
            let compressed = compress_adaptive(data).unwrap();
            assert_eq!(decompress_adaptive(&compressed).unwrap(), *data);
        }
    }

    #[test]
    fn truncate_errors() {
        assert!(decompress_adaptive(&[1]).is_err());
        assert!(compress_adaptive(&vec![0u8; 70000]).is_err());
    }

    #[test]
    fn message_codec_round_trip() {
        let codec = create_message_huffman();
        let mut bits = Vec::new();
        for &byte in b"Hello, Quake World!" {
            codec.encode_symbol(byte, &mut |bit| bits.push(bit));
        }
        let mut index = 0usize;
        let mut decoded = Vec::new();
        while index < bits.len() {
            let mut get_bit = || {
                let value = bits[index];
                index += 1;
                value
            };
            decoded.push(codec.decode_symbol(&mut get_bit).unwrap());
        }
        assert_eq!(decoded, b"Hello, Quake World!");
    }
}
