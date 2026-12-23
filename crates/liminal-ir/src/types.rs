//! Types: the scalar types values have, and the memory types that live
//! behind pointers, with their C layout.

use std::fmt;

/// The type of a value: what a local, a parameter or an expression holds.
///
/// Integers are signed (`i*`) or unsigned (`u*`): the sign decides how
/// division, remainder, comparisons, right shifts and widening casts
/// behave. `bool` is one byte in memory and in calls, as C's `_Bool` is.
/// `ptr` is an address, 64 bits wide: Liminal targets 64-bit machines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Type {
    /// A signed 8-bit integer.
    I8,
    /// A signed 16-bit integer.
    I16,
    /// A signed 32-bit integer.
    I32,
    /// A signed 64-bit integer.
    I64,
    /// An unsigned 8-bit integer.
    U8,
    /// An unsigned 16-bit integer.
    U16,
    /// An unsigned 32-bit integer.
    U32,
    /// An unsigned 64-bit integer.
    U64,
    /// An IEEE 754 single-precision number.
    F32,
    /// An IEEE 754 double-precision number.
    F64,
    /// `true` or `false`.
    Bool,
    /// An address.
    Ptr,
}

impl Type {
    /// Every type, in the order the text form lists them.
    pub const ALL: [Self; 12] = [
        Self::I8,
        Self::I16,
        Self::I32,
        Self::I64,
        Self::U8,
        Self::U16,
        Self::U32,
        Self::U64,
        Self::F32,
        Self::F64,
        Self::Bool,
        Self::Ptr,
    ];

    /// The type's name in the text form, such as `i64`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::Bool => "bool",
            Self::Ptr => "ptr",
        }
    }

    /// The type a name in the text form means.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }

    /// Bytes the type takes in memory, which is also its alignment.
    #[must_use]
    pub fn size(self) -> u64 {
        match self {
            Self::I8 | Self::U8 | Self::Bool => 1,
            Self::I16 | Self::U16 => 2,
            Self::I32 | Self::U32 | Self::F32 => 4,
            Self::I64 | Self::U64 | Self::F64 | Self::Ptr => 8,
        }
    }

    /// Bits the type takes.
    #[must_use]
    pub fn bits(self) -> u32 {
        // At most 8 bytes, so this cannot overflow.
        u32::try_from(self.size() * 8).unwrap_or(64)
    }

    /// Whether the type is an integer, signed or not.
    #[must_use]
    pub fn is_int(self) -> bool {
        matches!(
            self,
            Self::I8
                | Self::I16
                | Self::I32
                | Self::I64
                | Self::U8
                | Self::U16
                | Self::U32
                | Self::U64
        )
    }

    /// Whether the type is a signed integer.
    #[must_use]
    pub fn is_signed(self) -> bool {
        matches!(self, Self::I8 | Self::I16 | Self::I32 | Self::I64)
    }

    /// Whether the type is a floating-point number.
    #[must_use]
    pub fn is_float(self) -> bool {
        matches!(self, Self::F32 | Self::F64)
    }

    /// The smallest and largest value of an integer type, as `i128`.
    #[must_use]
    pub fn int_range(self) -> Option<(i128, i128)> {
        if !self.is_int() {
            return None;
        }
        let bits = self.bits();
        Some(if self.is_signed() {
            (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
        } else {
            (0, (1i128 << bits) - 1)
        })
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Where the fields of a struct are, laid out as C lays them out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// Bytes the whole takes, a multiple of its alignment.
    pub size: u64,
    /// The alignment of the whole: that of its most aligned part.
    pub align: u64,
    /// The offset of each field, in order.
    pub offsets: Vec<u64>,
}

/// `at`, rounded up to a multiple of `align` (a power of two).
#[must_use]
pub fn align_to(at: u64, align: u64) -> u64 {
    at.div_ceil(align.max(1)) * align.max(1)
}

impl Layout {
    /// The layout of fields with these sizes and alignments, in order:
    /// each at the next offset its alignment allows, and the whole padded
    /// to a multiple of the largest alignment. `None` if it would not fit
    /// in 64 bits.
    #[must_use]
    pub fn of_fields(fields: &[(u64, u64)]) -> Option<Self> {
        let mut at: u64 = 0;
        let mut align: u64 = 1;
        let mut offsets = Vec::with_capacity(fields.len());
        for &(size, field_align) in fields {
            align = align.max(field_align);
            at = align_to(at, field_align);
            offsets.push(at);
            at = at.checked_add(size)?;
        }
        let size = at.checked_next_multiple_of(align)?;
        Some(Self {
            size,
            align,
            offsets,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_back() {
        for t in Type::ALL {
            assert_eq!(Type::from_name(t.name()), Some(t));
        }
        assert_eq!(Type::from_name("int"), None);
    }

    #[test]
    fn ranges() {
        assert_eq!(Type::I8.int_range(), Some((-128, 127)));
        assert_eq!(Type::U64.int_range(), Some((0, u64::MAX.into())));
        assert_eq!(Type::F64.int_range(), None);
    }

    #[test]
    fn c_layout() {
        // struct { char c; double d; short s; } is 24 bytes, aligned to 8.
        let layout = Layout::of_fields(&[(1, 1), (8, 8), (2, 2)]).unwrap();
        assert_eq!(layout.offsets, [0, 8, 16]);
        assert_eq!((layout.size, layout.align), (24, 8));
        assert_eq!(Layout::of_fields(&[]).unwrap().size, 0);
    }
}
