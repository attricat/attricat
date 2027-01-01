crate::code_enum! {
    /// How a file names the records a relationship links to.
    pub enum RelationshipMatch (UnknownRelationshipMatch: "relationship match") {
        /// The target's display label in the default context.
        Label => "label",
        /// The target's first unique key that has one attribute.
        Key => "key",
    }
}
