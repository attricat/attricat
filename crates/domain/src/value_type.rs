//! Attribute value types: what an attribute stores. Blueprints declare them
//! by code, and attributes and stored values carry the code.

crate::code_enum! {
    /// The value type an attribute declares.
    pub enum ValueType (UnknownValueType: "value type") {
        String => "string",
        Number => "number",
        Integer => "integer",
        Boolean => "boolean",
        Date => "date",
        Datetime => "datetime",
        Time => "time",
        Json => "json",
        /// Stored as record links, not an attribute value.
        Relationship => "relationship",
        /// File metadata is stored in attribute_file_references, not a native
        /// attribute_values value column.
        File => "file",
        /// The records that are part of this one, such as an order's lines:
        /// records of another blueprint whose relationship links back here.
        /// Read from those links; it holds no value of its own.
        OwnedRecords => "owned_records",
    }
}

impl ValueType {
    /// Whether a value of this type may be copied into an attribute of
    /// `target` type by `default_from`: the same type, or an `integer` into a
    /// `number`.
    pub fn copies_into(self, target: Self) -> bool {
        self == target || (self == Self::Integer && target == Self::Number)
    }

    /// A single comparable value: every type but `json`, `relationship` and
    /// `file`. Scalars sort, take presence filters and render in table cells.
    pub const fn is_scalar(self) -> bool {
        match self {
            Self::String
            | Self::Number
            | Self::Integer
            | Self::Boolean
            | Self::Date
            | Self::Datetime
            | Self::Time => true,
            Self::Json | Self::Relationship | Self::File | Self::OwnedRecords => false,
        }
    }

    /// Whether records hold values of this type that clients write: every
    /// type but `owned_records`, which is read from the owned records' links.
    pub const fn holds_values(self) -> bool {
        !matches!(self, Self::OwnedRecords)
    }

    /// `number` or `integer`: the types a view may show with a unit `suffix`.
    pub const fn is_numeric(self) -> bool {
        matches!(self, Self::Number | Self::Integer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip_and_are_unique() {
        crate::codes::assert_codes_round_trip(ValueType::ALL, ValueType::as_str, ValueType::parse);
    }
}
