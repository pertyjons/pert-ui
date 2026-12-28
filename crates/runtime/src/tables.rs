//! One declaration for an enum of roles and what each role has built in, so
//! that a role cannot lack its value, and a value cannot belong to another role.

/// Declares a fieldless enum with a constant that lists every variant, in
/// declaration order. With a value beside each variant, a second constant holds
/// the values; index it with the variant. The arrays' length is the variant
/// count, for per-variant tables and bit masks.
macro_rules! roles {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $($(#[$role_meta:meta])* $role:ident,)+
        }
        $list_vis:vis const $list:ident;
    ) => {
        $(#[$meta])*
        $vis enum $name {
            $($(#[$role_meta])* $role,)+
        }
        $list_vis const $list: [$name; [$($name::$role),+].len()] = [$($name::$role),+];
    };
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $($(#[$role_meta:meta])* $role:ident = $value:expr,)+
        }
        $list_vis:vis const $list:ident;
        $values_vis:vis const $values:ident: [$type:ty];
    ) => {
        crate::tables::roles! {
            $(#[$meta])*
            $vis enum $name {
                $($(#[$role_meta])* $role,)+
            }
            $list_vis const $list;
        }
        $values_vis const $values: [$type; $list.len()] = [$($value),+];
    };
}
pub(crate) use roles;
