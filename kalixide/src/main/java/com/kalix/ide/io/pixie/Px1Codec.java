package com.kalix.ide.io.pixie;

import java.io.IOException;
import java.util.Arrays;

/**
 * The {@code px1} codec: each value is stored as its XOR with the previous value, written
 * within a window of bit positions. The byte-level description is in
 * {@code docs/pixie-format.md}. The engine's {@code src/io/pixie/px1.rs} produces the same
 * bytes; {@code PixieFixtureTest} holds the two to that.
 */
final class Px1Codec {

    /**
     * Bits a new window costs over reusing the current one: 5 for {@code lead} and 6 for the
     * width. The encoder keeps a window while it wastes no more than this.
     */
    private static final int NEW_WINDOW_COST = 11;

    private static final String SHORT = "px1 block ends before its last value";

    private Px1Codec() {
    }

    /** Writes bits most significant first, through a 64-bit accumulator. */
    private static final class BitWriter {
        private byte[] bytes;
        private int length;
        private long acc;
        /** Bits held in {@code acc}, from its top. Always below 64. */
        private int filled;

        BitWriter(int capacity) {
            bytes = new byte[capacity];
        }

        /** Appends the low {@code bits} of {@code value}. {@code bits} is 1 to 64, and the bits of {@code value} above them must be zero. */
        void write(long value, int bits) {
            int free = 64 - filled;
            if (bits < free) {
                acc |= value << (free - bits);
                filled += bits;
            } else {
                int spill = bits - free;
                acc |= spill == 0 ? value : value >>> spill;
                if (length + 8 > bytes.length) {
                    bytes = Arrays.copyOf(bytes, bytes.length * 2 + 8);
                }
                for (int i = 0; i < 8; i++) {
                    bytes[length++] = (byte) (acc >>> (56 - 8 * i));
                }
                acc = spill == 0 ? 0 : value << (64 - spill);
                filled = spill;
            }
        }

        byte[] finish() {
            int tail = (filled + 7) / 8;
            byte[] result = Arrays.copyOf(bytes, length + tail);
            for (int i = 0; i < tail; i++) {
                result[length + i] = (byte) (acc >>> (56 - 8 * i));
            }
            return result;
        }
    }

    /** The block for {@code values[from..to)}. The range must not be empty. */
    static byte[] encode(double[] values, int from, int to) {
        BitWriter writer = new BitWriter((to - from) * 8 + 8);
        long previous = Double.doubleToRawLongBits(values[from]);
        writer.write(previous, 64);

        // The current window. Not set until the first changed value.
        boolean hasWindow = false;
        int windowLead = 0;
        int windowTrail = 0;
        for (int i = from + 1; i < to; i++) {
            long bits = Double.doubleToRawLongBits(values[i]);
            long x = bits ^ previous;
            previous = bits;
            if (x == 0) {
                writer.write(0, 1);
                continue;
            }
            int leading = Long.numberOfLeadingZeros(x);
            int trail = Long.numberOfTrailingZeros(x);
            int lead = Math.min(leading, 31);
            int width = 64 - lead - trail;
            int windowWidth = 64 - windowLead - windowTrail;
            if (hasWindow && leading >= windowLead && trail >= windowTrail
                    && windowWidth <= width + NEW_WINDOW_COST) {
                writer.write(0b10, 2);
                writer.write(x >>> windowTrail, windowWidth);
            } else {
                writer.write(0b11L << 11 | (long) lead << 6 | (width - 1), 13);
                writer.write(x >>> trail, width);
                hasWindow = true;
                windowLead = lead;
                windowTrail = trail;
            }
        }
        return writer.finish();
    }

    /** Reads bits most significant first. */
    private static final class BitReader {
        private final byte[] data;
        /** Position of the next bit, counted from the start of {@code data}. */
        private long position;

        BitReader(byte[] data) {
            this.data = data;
        }

        /** Reads {@code bits} bits, 1 to 56. */
        long readShort(int bits) throws IOException {
            if (position + bits > data.length * 8L) {
                throw new PixieFormatException(SHORT);
            }
            int at = (int) (position >>> 3);
            long word = 0;
            for (int i = 0; i < 8; i++) {
                word = word << 8 | (at + i < data.length ? data[at + i] & 0xFFL : 0);
            }
            // After the shift left by up to 7, at least 57 valid bits remain.
            long value = (word << (position & 7)) >>> (64 - bits);
            position += bits;
            return value;
        }

        /** Reads {@code bits} bits, 1 to 64. */
        long read(int bits) throws IOException {
            if (bits <= 56) {
                return readShort(bits);
            }
            long high = readShort(bits - 32);
            return high << 32 | readShort(32);
        }
    }

    /** Decodes the {@code count} values of {@code block} into {@code out}, starting at {@code outOffset}. {@code count} is at least 1. */
    static void decode(byte[] block, int count, double[] out, int outOffset) throws IOException {
        BitReader reader = new BitReader(block);
        long previous = reader.read(64);
        out[outOffset] = Double.longBitsToDouble(previous);

        boolean hasWindow = false;
        int lead = 0;
        int trail = 0;
        for (int i = 1; i < count; i++) {
            if (reader.readShort(1) == 1) {
                if (reader.readShort(1) == 1) {
                    long header = reader.readShort(11);
                    lead = (int) (header >>> 6);
                    int width = (int) (header & 63) + 1;
                    if (lead + width > 64) {
                        throw new PixieFormatException("px1 block sets a window of " + width + " bits below " + lead + " leading bits");
                    }
                    trail = 64 - lead - width;
                    hasWindow = true;
                }
                if (!hasWindow) {
                    throw new PixieFormatException("px1 block uses a window before setting one");
                }
                previous ^= reader.read(64 - lead - trail) << trail;
            }
            out[outOffset + i] = Double.longBitsToDouble(previous);
        }

        // The block must be used up: only zero padding to the end of the last byte.
        int used = (int) ((reader.position + 7) / 8);
        int padding = (int) (used * 8L - reader.position);
        boolean paddingIsZero = padding == 0 || (block[used - 1] & ((1 << padding) - 1)) == 0;
        if (used != block.length || !paddingIsZero) {
            throw new PixieFormatException("px1 block holds " + block.length + " bytes but its " + count + " values end after " + used);
        }
    }
}
