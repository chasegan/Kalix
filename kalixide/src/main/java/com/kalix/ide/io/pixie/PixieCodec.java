package com.kalix.ide.io.pixie;

import java.io.IOException;
import java.util.Optional;

/**
 * The codecs a Pixie block can use. Each turns the values of one block into bytes and back,
 * bit for bit, with no state from any other block ({@code docs/pixie-format.md}).
 *
 * <p>The engine's {@code get_result} reply names one of these in its {@code codec} field, and
 * its payload is one block of that codec.
 */
public enum PixieCodec {
    /** The values as they are, 8 bytes each. */
    RAW(0, "raw"),
    /** Each value as its XOR with the previous value. */
    PX1(1, "px1"),
    /** The bytes of the values regrouped, then compressed with LZ4. */
    LZ4S(2, "lz4s");

    /** The codec a writer uses when none is asked for. */
    public static final PixieCodec DEFAULT = LZ4S;

    private final int id;
    private final String codecName;

    PixieCodec(int id, String codecName) {
        this.id = id;
        this.codecName = codecName;
    }

    /** The id stored in a block table entry. */
    public int id() {
        return id;
    }

    /** The codec's name, as {@code kalix convert --codec} and the engine's replies give it. */
    public String codecName() {
        return codecName;
    }

    public static Optional<PixieCodec> byId(int id) {
        for (PixieCodec codec : values()) {
            if (codec.id == id) {
                return Optional.of(codec);
            }
        }
        return Optional.empty();
    }

    public static Optional<PixieCodec> byName(String name) {
        for (PixieCodec codec : values()) {
            if (codec.codecName.equals(name)) {
                return Optional.of(codec);
            }
        }
        return Optional.empty();
    }

    /**
     * The fewest bytes a block of {@code count} values can take. A reader refuses a shorter
     * block before reading it, so a damaged or crafted block table cannot claim more values
     * than the file could hold.
     */
    long minBlockLength(long count) {
        return switch (this) {
            case RAW -> count * 8;
            // The first value whole, then at least one bit for each later value.
            case PX1 -> 8 + (count - 1 + 7) / 8;
            // An LZ4 length grows by at most 255 for each byte that extends it.
            case LZ4S -> count * 8 / 255;
        };
    }

    /** The block for {@code values[from..to)}. The range must not be empty. */
    public byte[] encode(double[] values, int from, int to) {
        return switch (this) {
            case RAW -> rawBytes(values, from, to);
            case PX1 -> Px1Codec.encode(values, from, to);
            case LZ4S -> Lz4Block.compress(regroup(values, from, to));
        };
    }

    /**
     * Decodes the {@code count} values of {@code block} into {@code out}, starting at
     * {@code outOffset}. Fails unless the block yields {@code count} values with no bytes left
     * over.
     */
    public void decode(byte[] block, int count, double[] out, int outOffset) throws IOException {
        switch (this) {
            case RAW -> {
                if (block.length != count * 8L) {
                    throw new PixieFormatException("raw block holds " + block.length + " bytes where " + count * 8L + " are expected");
                }
                for (int i = 0; i < count; i++) {
                    long bits = 0;
                    for (int k = 7; k >= 0; k--) {
                        bits = bits << 8 | (block[i * 8 + k] & 0xFFL);
                    }
                    out[outOffset + i] = Double.longBitsToDouble(bits);
                }
            }
            case PX1 -> Px1Codec.decode(block, count, out, outOffset);
            case LZ4S -> {
                byte[] bytes = Lz4Block.decompress(block, Math.multiplyExact(count, 8));
                for (int i = 0; i < count; i++) {
                    long bits = 0;
                    for (int k = 7; k >= 0; k--) {
                        bits = bits << 8 | (bytes[k * count + i] & 0xFFL);
                    }
                    out[outOffset + i] = Double.longBitsToDouble(bits);
                }
            }
        }
    }

    private static byte[] rawBytes(double[] values, int from, int to) {
        byte[] out = new byte[(to - from) * 8];
        for (int i = from; i < to; i++) {
            long bits = Double.doubleToRawLongBits(values[i]);
            for (int k = 0; k < 8; k++) {
                out[(i - from) * 8 + k] = (byte) (bits >>> (8 * k));
            }
        }
        return out;
    }

    /**
     * Byte 0 of every value, then byte 1 of every value, up to byte 7. Byte 0 is the least
     * significant. Bytes that vary alike end up side by side, which is what LZ4 can compress.
     */
    private static byte[] regroup(double[] values, int from, int to) {
        int n = to - from;
        byte[] out = new byte[n * 8];
        for (int i = 0; i < n; i++) {
            long bits = Double.doubleToRawLongBits(values[from + i]);
            for (int k = 0; k < 8; k++) {
                out[k * n + i] = (byte) (bits >>> (8 * k));
            }
        }
        return out;
    }
}
