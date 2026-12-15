# Shared by the NMK E2E scripts: `require File.expand_path('tests/e2e/fixtures/xxh3.rb')`.
# XXH3-64（seed 0，输入 ≤ 128 字节）：gsdv 的 N ID 与 NMK 目录名用它哈希路径。
module Xxh3
  M64 = (1 << 64) - 1
  SECRET = [
    0xb8, 0xfe, 0x6c, 0x39, 0x23, 0xa4, 0x4b, 0xbe, 0x7c, 0x01, 0x81, 0x2c, 0xf7, 0x21, 0xad, 0x1c,
    0xde, 0xd4, 0x6d, 0xe9, 0x83, 0x90, 0x97, 0xdb, 0x72, 0x40, 0xa4, 0xa4, 0xb7, 0xb3, 0x67, 0x1f,
    0xcb, 0x79, 0xe6, 0x4e, 0xcc, 0xc0, 0xe5, 0x78, 0x82, 0x5a, 0xd0, 0x7d, 0xcc, 0xff, 0x72, 0x21,
    0xb8, 0x08, 0x46, 0x74, 0xf7, 0x43, 0x24, 0x8e, 0xe0, 0x35, 0x90, 0xe6, 0x81, 0x3a, 0x26, 0x4c,
    0x3c, 0x28, 0x52, 0xbb, 0x91, 0xc3, 0x00, 0xcb, 0x88, 0xd0, 0x65, 0x8b, 0x1b, 0x53, 0x2e, 0xa3,
    0x71, 0x64, 0x48, 0x97, 0xa2, 0x0d, 0xf9, 0x4e, 0x38, 0x19, 0xef, 0x46, 0xa9, 0xde, 0xac, 0xd8,
    0xa8, 0xfa, 0x76, 0x3f, 0xe3, 0x9c, 0x34, 0x3f, 0xf9, 0xdc, 0xbb, 0xc7, 0xc7, 0x0b, 0x4f, 0x1d,
    0x8a, 0x51, 0xe0, 0x4b, 0xcd, 0xb4, 0x59, 0x31, 0xc8, 0x9f, 0x7e, 0xc9, 0xd9, 0x78, 0x73, 0x64
  ].pack('C*').freeze

  module_function

  # 小端读 8 / 4 字节。示例：r64(SECRET, 0)。
  def r64(bytes, at) = bytes.byteslice(at, 8).unpack1('Q<')
  def r32(bytes, at) = bytes.byteslice(at, 4).unpack1('L<')
  # 128 位乘积高低折叠。示例：fold(2, 3) -> 6。
  def fold(a, b) = ((a * b) & M64) ^ ((a * b) >> 64)
  def rotl(v, r) = ((v << r) | (v >> (64 - r))) & M64
  def bswap(v) = [v].pack('Q<').unpack1('Q>')

  # XXH3 的末端混合。示例：avalanche(0) -> 0。
  def avalanche(h)
    h ^= h >> 37
    h = (h * 0x165667919E3779F9) & M64
    h ^ (h >> 32)
  end

  # XXH64 的末端混合。
  def avalanche64(h)
    h ^= h >> 33
    h = (h * 0xC2B2AE3D27D4EB4F) & M64
    h ^= h >> 29
    h = (h * 0x165667B19E3779F9) & M64
    h ^ (h >> 32)
  end

  # 4..8 字节的末端混合。
  def strong(h, len)
    h ^= rotl(h, 49) ^ rotl(h, 24)
    h = (h * 0x9FB21C651E98DF25) & M64
    h ^= ((h >> 35) + len) & M64
    h = (h * 0x9FB21C651E98DF25) & M64
    h ^ (h >> 28)
  end

  # 16 字节一组与密钥混合。
  def mix16(bytes, at, key) = fold(r64(bytes, at) ^ r64(SECRET, key), r64(bytes, at + 8) ^ r64(SECRET, key + 8))

  # 16 位小写十六进制。示例：hex('orbit-api') -> "…"（16 位）。
  def hex(text)
    s = text.b
    len = s.bytesize
    h = case len
        when 0 then avalanche64(r64(SECRET, 56) ^ r64(SECRET, 64))
        when 1..3
          combo = (s.getbyte(0) << 16) | (s.getbyte(len >> 1) << 24) | s.getbyte(len - 1) | (len << 8)
          avalanche64(combo ^ (r32(SECRET, 0) ^ r32(SECRET, 4)))
        when 4..8
          keyed = ((r32(s, len - 4) + (r32(s, 0) << 32)) & M64) ^ (r64(SECRET, 8) ^ r64(SECRET, 16))
          strong(keyed, len)
        when 9..16
          lo = r64(s, 0) ^ (r64(SECRET, 24) ^ r64(SECRET, 32))
          hi = r64(s, len - 8) ^ (r64(SECRET, 40) ^ r64(SECRET, 48))
          avalanche((len + bswap(lo) + hi + fold(lo, hi)) & M64)
        when 17..128
          acc = (len * 0x9E3779B185EBCA87) & M64
          if len > 32
            if len > 64
              if len > 96
                acc = (acc + mix16(s, 48, 96) + mix16(s, len - 64, 112)) & M64
              end
              acc = (acc + mix16(s, 32, 64) + mix16(s, len - 48, 80)) & M64
            end
            acc = (acc + mix16(s, 16, 32) + mix16(s, len - 32, 48)) & M64
          end
          avalanche((acc + mix16(s, 0, 0) + mix16(s, len - 16, 16)) & M64)
        else abort "xxh3 fixture supports up to 128 bytes: #{text}"
        end
    format('%016x', h)
  end
end
