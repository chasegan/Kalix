package com.kalix.ide.io.pixie;

import java.io.IOException;
import java.util.Arrays;

/**
 * LZ4 block compression, as used by the {@code lz4s} codec. This is the bare block format
 * (no frame): see https://github.com/lz4/lz4/blob/dev/doc/lz4_Block_format.md.
 *
 * <p>The decoder accepts any valid block. The encoder is a single greedy pass with fixed
 * matching rules. It repeats the engine's {@code src/io/pixie/lz4.rs} step for step, so both
 * produce the same bytes; {@code PixieFixtureTest} holds them to that.
 */
final class Lz4Block {

    /** The hash table has 2^14 entries. */
    private static final int HASH_LOG = 14;
    private static final int MIN_MATCH = 4;
    /** The block format's end rules: the last 5 bytes are literals, and the last match starts at least 12 bytes before the end. */
    private static final int LAST_LITERALS = 5;
    private static final int MATCH_START_MARGIN = 12;
    private static final int MAX_OFFSET = 65_535;
    /** After each 2^6 positions tried without a match, the search steps one byte further. */
    private static final int SKIP_SHIFT = 6;

    private Lz4Block() {
    }

    /** A byte array that grows as it is written. */
    private static final class Output {
        private byte[] bytes;
        private int length;

        Output(int capacity) {
            bytes = new byte[Math.max(16, capacity)];
        }

        void put(int value) {
            reserve(1);
            bytes[length++] = (byte) value;
        }

        void put(byte[] source, int from, int count) {
            reserve(count);
            System.arraycopy(source, from, bytes, length, count);
            length += count;
        }

        private void reserve(int more) {
            if (length + more > bytes.length) {
                bytes = Arrays.copyOf(bytes, Math.max(bytes.length * 2, length + more));
            }
        }

        byte[] toArray() {
            return Arrays.copyOf(bytes, length);
        }
    }

    private static int readInt(byte[] bytes, int at) {
        return (bytes[at] & 0xFF)
            | (bytes[at + 1] & 0xFF) << 8
            | (bytes[at + 2] & 0xFF) << 16
            | (bytes[at + 3] & 0xFF) << 24;
    }

    /** The number of bytes that agree from {@code a} and {@code b} onward, with {@code b} stopping at {@code limit}. */
    private static int commonLength(byte[] bytes, int a, int b, int limit) {
        int start = b;
        while (b < limit && bytes[a] == bytes[b]) {
            a++;
            b++;
        }
        return b - start;
    }

    /** Writes a length beyond the 15 a token nibble holds. */
    private static void putLength(Output out, int rest) {
        while (rest >= 255) {
            out.put(255);
            rest -= 255;
        }
        out.put(rest);
    }

    private static void putLiterals(Output out, byte[] source, int from, int to, int matchNibble) {
        int count = to - from;
        out.put(Math.min(count, 15) << 4 | matchNibble);
        if (count >= 15) {
            putLength(out, count - 15);
        }
        out.put(source, from, count);
    }

    /** Compresses {@code source} as one LZ4 block. */
    static byte[] compress(byte[] source) {
        int n = source.length;
        Output out = new Output(n / 2 + 16);
        int anchor = 0; // start of the literals not yet written

        if (n > MATCH_START_MARGIN) {
            // Each entry is a position plus one; zero means empty.
            int[] table = new int[1 << HASH_LOG];
            int lastMatchStart = n - MATCH_START_MARGIN;
            int matchLimit = n - LAST_LITERALS;
            int at = 0;
            int misses = 0; // positions tried since the last match
            while (at <= lastMatchStart) {
                int sequence = readInt(source, at);
                int hash = (sequence * -1640531535) >>> (32 - HASH_LOG); // 2654435761, as an int
                int candidate = table[hash];
                table[hash] = at + 1;

                boolean found = candidate != 0
                    && at - (candidate - 1) <= MAX_OFFSET
                    && readInt(source, candidate - 1) == sequence;
                if (!found) {
                    at += 1 + (misses >> SKIP_SHIFT);
                    misses++;
                    continue;
                }
                // The search steps over bytes, so the match may begin earlier than
                // where it was found. Take it back as far as the bytes agree.
                int from = candidate - 1;
                int begin = at;
                while (begin > anchor && from > 0 && source[begin - 1] == source[from - 1]) {
                    begin--;
                    from--;
                }
                int length = commonLength(source, from, begin, matchLimit);
                int extra = length - MIN_MATCH;
                putLiterals(out, source, anchor, begin, Math.min(extra, 15));
                int offset = begin - from;
                out.put(offset & 0xFF);
                out.put(offset >>> 8);
                if (extra >= 15) {
                    putLength(out, extra - 15);
                }
                at = begin + length;
                anchor = at;
                misses = 0;
            }
        }
        putLiterals(out, source, anchor, n, 0);
        return out.toArray();
    }

    /** Decompresses {@code block} into exactly {@code size} bytes. */
    static byte[] decompress(byte[] block, int size) throws IOException {
        byte[] out = new byte[size];
        int written = 0;
        int at = 0;

        while (true) {
            if (at >= block.length) {
                throw new PixieFormatException("lz4 block ends inside a sequence");
            }
            int token = block[at++] & 0xFF;

            int literals = token >>> 4;
            if (literals == 15) {
                int more;
                do {
                    if (at >= block.length) {
                        throw new PixieFormatException("lz4 block ends inside a sequence");
                    }
                    more = block[at++] & 0xFF;
                    literals += more;
                    // Literals are bytes of the block, so a longer run cannot be there.
                    // Stopping here also keeps the count from overflowing an int.
                    if (literals > block.length) {
                        throw new PixieFormatException("lz4 block ends inside a sequence");
                    }
                } while (more == 255);
            }
            if (literals > block.length - at) {
                throw new PixieFormatException("lz4 block ends inside a sequence");
            }
            if (literals > size - written) {
                throw new PixieFormatException("lz4 block decompresses to more than " + size + " bytes");
            }
            System.arraycopy(block, at, out, written, literals);
            written += literals;
            at += literals;
            if (at == block.length) {
                break; // the last sequence is literals only
            }

            if (block.length - at < 2) {
                throw new PixieFormatException("lz4 block ends inside a sequence");
            }
            int offset = (block[at] & 0xFF) | (block[at + 1] & 0xFF) << 8;
            at += 2;
            if (offset == 0 || offset > written) {
                throw new PixieFormatException("lz4 block copies from " + offset + " bytes back with " + written + " written");
            }
            int length = token & 15;
            if (length == 15) {
                int more;
                do {
                    if (at >= block.length) {
                        throw new PixieFormatException("lz4 block ends inside a sequence");
                    }
                    more = block[at++] & 0xFF;
                    length += more;
                    // A longer match cannot fit the output. Stopping here also keeps
                    // the count from overflowing an int.
                    if (length > size) {
                        throw new PixieFormatException("lz4 block decompresses to more than " + size + " bytes");
                    }
                } while (more == 255);
            }
            length += MIN_MATCH;
            if (length > size - written) {
                throw new PixieFormatException("lz4 block decompresses to more than " + size + " bytes");
            }
            // The copy may overlap what it writes: the bytes from `from` repeat with
            // period `offset`, so each pass can copy all that is there so far.
            int from = written - offset;
            int remaining = length;
            while (remaining > 0) {
                int take = Math.min(remaining, written - from);
                System.arraycopy(out, from, out, written, take);
                written += take;
                remaining -= take;
            }
        }

        if (written != size) {
            throw new PixieFormatException("lz4 block decompresses to " + written + " bytes where " + size + " are expected");
        }
        return out;
    }
}
