//! Classes, attribute lookup and method binding.
//!
//! Names are always interned str values, so lookups compare and hash cached words and
//! never build Rust strings. The interpreter also keeps an inline cache per attribute
//! instruction (see `cache.rs`); the functions here are the slow paths that fill it.

use crate::heap::{Layout, TypeId};
use crate::value::Value;

use super::builtins::{self, StaticObj, cls};
use super::object::*;
use super::ops::Flow;
use super::{Action, Exc, R, Vm};

impl Vm {
    /// The class of any value: a static builtin class or a user class object.
    pub(crate) fn class_of(&self, v: Value) -> Value {
        let c = Value::static_obj;
        if v.is_float() {
            return c(cls::FLOAT);
        }
        if v.as_small_int().is_some() {
            return c(cls::INT);
        }
        if v.as_bool().is_some() {
            return c(cls::BOOL);
        }
        if v.is_none() {
            return c(cls::NONETYPE);
        }
        if v.is_short_str() {
            return c(cls::STR);
        }
        if let Some(idx) = v.as_static() {
            return match builtins::statics().get(idx) {
                StaticObj::Class(_) => c(cls::TYPE),
                StaticObj::Func(_) => c(cls::BUILTIN_FUNCTION),
                StaticObj::Singleton(_) => c(cls::OBJECT),
            };
        }
        let Some(r) = v.as_ref() else {
            return c(cls::OBJECT);
        };
        let ty = self.heap.type_of(r);
        match self.kinds[ty.0 as usize] {
            Kind::Int64 => c(cls::INT),
            Kind::Str => c(cls::STR),
            Kind::Bytes => c(cls::BYTES),
            Kind::List => c(cls::LIST),
            Kind::Tuple => c(cls::TUPLE),
            Kind::Dict => c(cls::DICT),
            Kind::Set => c(cls::SET),
            Kind::Function => c(cls::FUNCTION),
            Kind::BoundMethod => c(cls::METHOD),
            Kind::Class => c(cls::TYPE),
            Kind::Module => c(cls::MODULE),
            Kind::Generator => c(cls::GENERATOR),
            Kind::Range => c(cls::RANGE),
            Kind::Slice => c(cls::SLICE),
            Kind::Iter => c(cls::ITERATOR),
            Kind::Super => c(cls::SUPER),
            Kind::Cell => c(cls::CELL),
            Kind::Wrapper => match self.int_field(v, 0) {
                WRAP_STATICMETHOD => c(cls::STATICMETHOD),
                WRAP_CLASSMETHOD => c(cls::CLASSMETHOD),
                _ => c(cls::PROPERTY),
            },
            Kind::Instance => self.type_class[ty.0 as usize],
            Kind::Values | Kind::RawData | Kind::Pending => c(cls::OBJECT),
        }
    }

    pub(crate) fn class_name(&self, class: Value) -> String {
        match class.as_static() {
            Some(idx) => builtins::statics().name(idx).to_string(),
            None => self.string(self.field(class, CLS_NAME)).unwrap_or_default(),
        }
    }

    pub(crate) fn type_name(&self, v: Value) -> String {
        self.class_name(self.class_of(v))
    }

    pub(crate) fn class_base(&self, class: Value) -> Option<Value> {
        match class.as_static() {
            Some(idx) => builtins::statics()
                .class(idx)
                .and_then(|c| c.base)
                .map(Value::static_obj),
            None => {
                let b = self.field(class, CLS_BASE);
                (!b.is_none()).then_some(b)
            }
        }
    }

    /// Whether `class` is `ancestor` or derives from it.
    pub(crate) fn is_subclass(&self, class: Value, ancestor: Value) -> bool {
        if ancestor == Value::static_obj(cls::OBJECT) {
            return true;
        }
        let mut c = Some(class);
        while let Some(k) = c {
            if k == ancestor {
                return true;
            }
            c = self.class_base(k);
        }
        false
    }

    pub(crate) fn is_class(&self, v: Value) -> bool {
        self.is_kind(v, Kind::Class)
            || v.as_static()
                .is_some_and(|i| builtins::statics().class(i).is_some())
    }

    /// Looks `name` (an interned str) up in a class and its bases. Returns the raw (unbound)
    /// attribute.
    pub(crate) fn class_lookup(&mut self, class: Value, name: Value) -> R<Option<Value>> {
        let mut c = Some(class);
        while let Some(k) = c {
            match k.as_static() {
                Some(idx) => {
                    let found = self
                        .str_of(name)
                        .and_then(|n| builtins::statics().method(idx, &n));
                    if let Some(m) = found {
                        return Ok(Some(Value::static_obj(m)));
                    }
                }
                None => {
                    let dict = self.field(k, CLS_DICT);
                    if let Some(v) = self.dict_get_str(dict, name) {
                        return Ok(Some(v));
                    }
                }
            }
            c = self.class_base(k);
        }
        Ok(None)
    }

    /// A special method defined by the user class of `obj`, if any. Builtin classes' own
    /// methods are not returned: the interpreter handles builtin types natively.
    pub(crate) fn lookup_special(&mut self, obj: Value, name: Value) -> R<Option<Value>> {
        if self.kind_of(obj) != Some(Kind::Instance) {
            return Ok(None);
        }
        let class = self.class_of(obj);
        if class.as_static().is_some() {
            return Ok(None);
        }
        let found = self.class_lookup(class, name)?;
        Ok(found.filter(|f| f.as_static().is_none()))
    }

    /// Creates a user class.
    pub(crate) fn make_class(
        &mut self,
        name: Value,
        base: Value,
        namespace: Value,
        own_fields: &[std::sync::Arc<str>],
    ) -> R<Value> {
        let name_str = self.string(name).unwrap_or_default();
        let base = if base.is_unbound() {
            Value::static_obj(cls::OBJECT)
        } else {
            base
        };
        if !self.is_class(base) {
            let t = self.type_name(base);
            return Err(self.exc(
                cls::TYPE_ERROR,
                format!("class {name_str}: base must be a class, not '{t}'"),
            ));
        }
        if let Some(idx) = base.as_static()
            && idx != cls::OBJECT
            && !builtins::is_exception_class(idx)
        {
            let base_name = builtins::statics().name(idx);
            return Err(self.exc(
                cls::TYPE_ERROR,
                format!("ComputePy classes can't inherit from the built-in type '{base_name}'"),
            ));
        }
        let hash_name = self.names.hash;
        if let Some(h) = self.dict_get_str(namespace, hash_name)
            && !h.is_none()
        {
            return Err(self.exc(
                cls::TYPE_ERROR,
                format!("class {name_str}: custom __hash__ is not supported in ComputePy (instances hash by identity)"),
            ));
        }

        let mut fields: Vec<Value> = match base.as_static() {
            Some(idx) if builtins::is_exception_class(idx) => {
                let mut f = Vec::new();
                for n in EXC_FIELDS {
                    f.push(self.intern(n)?);
                }
                f
            }
            Some(_) => Vec::new(),
            None => self.tuple_items(self.field(base, CLS_FIELDS)),
        };
        for f in own_fields {
            let v = self.intern(f)?;
            if !fields.contains(&v) {
                fields.push(v);
            }
        }
        let fields_tuple = self.new_tuple(&fields)?;
        let index = self.new_dict()?;
        for (i, &f) in fields.iter().enumerate() {
            self.table_set(index, f, int(i as i64))?;
        }

        let class = self.alloc(self.types.class, CLS_WORDS)?;
        let class = Value::heap(class);
        let ty: TypeId =
            self.register_user_type(&name_str, Layout::Values, Kind::Instance, class)?;
        // Instance fields start unset.
        self.heap.set_fill(ty, Value::UNBOUND);
        for (i, v) in [name, base, namespace, int(ty.0 as i64), fields_tuple, index]
            .into_iter()
            .enumerate()
        {
            self.set_field(class, i, v);
        }
        // Functions defined in the body remember their class, for zero-argument super().
        for (_, v) in self.table_items(namespace) {
            let f = match self.kind_of(v) {
                Some(Kind::Function) => v,
                Some(Kind::Wrapper) => self.field(v, 1),
                _ => continue,
            };
            if self.is_kind(f, Kind::Function) {
                self.set_field(f, FN_OWNER, class);
            }
        }
        Ok(class)
    }

    pub(crate) fn is_static_func(v: Value) -> bool {
        v.as_static()
            .is_some_and(|i| matches!(builtins::statics().get(i), StaticObj::Func(_)))
    }

    /// Binds a class attribute found for `obj` (an instance, or a class for classmethods).
    fn bind(&mut self, attr: Value, obj: Value, class: Value) -> R<Flow> {
        if Self::is_static_func(attr) {
            return Ok(Flow::Value(self.new_bound_method(obj, attr)?));
        }
        match self.kind_of(attr) {
            Some(Kind::Function) => Ok(Flow::Value(self.new_bound_method(obj, attr)?)),
            Some(Kind::Wrapper) => match self.int_field(attr, 0) {
                WRAP_STATICMETHOD => Ok(Flow::Value(self.field(attr, 1))),
                WRAP_CLASSMETHOD => {
                    let f = self.field(attr, 1);
                    Ok(Flow::Value(self.new_bound_method(class, f)?))
                }
                _ => {
                    let getter = self.field(attr, 1);
                    Ok(Flow::Call(getter, vec![obj], Action::Push))
                }
            },
            _ => Ok(Flow::Value(attr)),
        }
    }

    pub(crate) fn is_property(&self, v: Value) -> bool {
        self.is_kind(v, Kind::Wrapper) && self.int_field(v, 0) == WRAP_PROPERTY
    }

    /// The field slot for `name` in instances of `class`.
    pub(crate) fn field_slot(&mut self, class: Value, name: Value) -> R<Option<usize>> {
        if class.as_static().is_some() {
            // Builtin exception classes have the fixed exception fields.
            let n = self.str_of(name);
            let n = n.as_deref().unwrap_or("");
            return Ok(if self.class_is_exception(class) {
                EXC_FIELDS.iter().position(|f| *f == n)
            } else {
                None
            });
        }
        let index = self.field(class, CLS_FIELD_INDEX);
        Ok(self
            .table_get(index, name)?
            .and_then(|v| v.as_small_int())
            .map(|i| i as usize))
    }

    fn attribute_error(&mut self, obj: Value, name: Value) -> Exc {
        let name = self.string(name).unwrap_or_default();
        let msg = if self.is_class(obj) {
            format!(
                "type object '{}' has no attribute '{name}'",
                self.class_name(obj)
            )
        } else if self.is_kind(obj, Kind::Module) {
            let m = self.string(self.field(obj, MOD_NAME)).unwrap_or_default();
            format!("module '{m}' has no attribute '{name}'")
        } else {
            format!("'{}' object has no attribute '{name}'", self.type_name(obj))
        };
        self.exc(cls::ATTRIBUTE_ERROR, msg)
    }

    /// `obj.name`
    pub(crate) fn get_attr(&mut self, obj: Value, name: Value) -> R<Flow> {
        let names = self.names;
        match self.kind_of(obj) {
            Some(Kind::Instance) => {
                let class = self.class_of(obj);
                let class_attr = self.class_lookup(class, name)?;
                if let Some(a) = class_attr
                    && self.is_property(a)
                {
                    return self.bind(a, obj, class);
                }
                if let Some(i) = self.field_slot(class, name)? {
                    let v = self.field(obj, i);
                    if !v.is_unbound() {
                        return Ok(Flow::Value(v));
                    }
                }
                if name == names.value && self.exc_matches(obj, cls::STOP_ITERATION) {
                    return Ok(Flow::Value(self.stop_iteration_value(obj)));
                }
                if name == names.class {
                    return Ok(Flow::Value(class));
                }
                if let Some(a) = class_attr {
                    return self.bind(a, obj, class);
                }
                if let Some(getattr) = self.lookup_special(obj, names.getattr)? {
                    return Ok(Flow::Call(getattr, vec![obj, name], Action::Push));
                }
                Err(self.attribute_error(obj, name))
            }
            Some(Kind::Class) => {
                if name == names.name || name == names.qualname {
                    return Ok(Flow::Value(self.field(obj, CLS_NAME)));
                }
                if name == names.base {
                    return Ok(Flow::Value(self.field(obj, CLS_BASE)));
                }
                match self.class_lookup(obj, name)? {
                    Some(a)
                        if self.is_kind(a, Kind::Wrapper)
                            && self.int_field(a, 0) == WRAP_CLASSMETHOD =>
                    {
                        let f = self.field(a, 1);
                        Ok(Flow::Value(self.new_bound_method(obj, f)?))
                    }
                    Some(a)
                        if self.is_kind(a, Kind::Wrapper)
                            && self.int_field(a, 0) == WRAP_STATICMETHOD =>
                    {
                        Ok(Flow::Value(self.field(a, 1)))
                    }
                    Some(a) => Ok(Flow::Value(a)),
                    None => Err(self.attribute_error(obj, name)),
                }
            }
            Some(Kind::Module) => {
                let dict = self.module_dict(obj);
                match self.dict_get_str(dict, name) {
                    Some(v) if self.is_kind(v, Kind::Pending) => self.build_pending(v),
                    Some(v) => Ok(Flow::Value(v)),
                    None => Err(self.attribute_error(obj, name)),
                }
            }
            Some(Kind::Super) => {
                let start = self.field(obj, 0);
                let this = self.field(obj, 1);
                let base = self
                    .class_base(start)
                    .unwrap_or(Value::static_obj(cls::OBJECT));
                match self.class_lookup(base, name)? {
                    Some(a) => {
                        let class = self.class_of(this);
                        self.bind(a, this, class)
                    }
                    None => {
                        let n = self.string(name).unwrap_or_default();
                        Err(self.exc(
                            cls::ATTRIBUTE_ERROR,
                            format!("'super' object has no attribute '{n}'"),
                        ))
                    }
                }
            }
            Some(Kind::Function) if name == names.name => Ok(Flow::Value(self.field(obj, FN_NAME))),
            Some(Kind::Function) if name == names.qualname => {
                let code = self.int_field(obj, FN_CODE) as usize;
                let q = self.codes[code].qualname.clone();
                Ok(Flow::Value(self.new_str(&q)?))
            }
            Some(Kind::Range | Kind::Slice)
                if name == names.start || name == names.stop || name == names.step =>
            {
                let i = if name == names.start {
                    0
                } else if name == names.stop {
                    1
                } else {
                    2
                };
                Ok(Flow::Value(self.field(obj, i)))
            }
            _ => {
                if let Some(idx) = obj.as_static() {
                    if name == names.name {
                        let n = builtins::statics().name(idx).to_string();
                        return Ok(Flow::Value(self.new_str(&n)?));
                    }
                    if builtins::statics().class(idx).is_some()
                        && let Some(m) = self
                            .str_of(name)
                            .and_then(|n| builtins::statics().method(idx, &n))
                    {
                        return Ok(Flow::Value(Value::static_obj(m)));
                    }
                    return Err(self.attribute_error(obj, name));
                }
                // Builtin values: methods of their class, bound to the value.
                match self.builtin_method(obj, name) {
                    Some(m) => Ok(Flow::Value(
                        self.new_bound_method(obj, Value::static_obj(m))?,
                    )),
                    None => Err(self.attribute_error(obj, name)),
                }
            }
        }
    }

    /// The static method `name` of a builtin value's class.
    pub(crate) fn builtin_method(&self, obj: Value, name: Value) -> Option<u32> {
        let idx = self.class_of(obj).as_static()?;
        builtins::statics().method(idx, &self.str_of(name)?)
    }

    /// `obj.name` for a method call: returns `(callable, self)` where `self` is UNBOUND if
    /// the callable is already bound or isn't a method.
    pub(crate) fn get_method(
        &mut self,
        obj: Value,
        name: Value,
    ) -> R<Result<(Value, Value), Flow>> {
        match self.kind_of(obj) {
            Some(Kind::Instance) => {
                let class = self.class_of(obj);
                if class.as_static().is_none()
                    && let Some(i) = self.field_slot(class, name)?
                {
                    let v = self.field(obj, i);
                    if !v.is_unbound() {
                        return Ok(Ok((v, Value::UNBOUND)));
                    }
                }
                match self.class_lookup(class, name)? {
                    Some(f) if self.is_kind(f, Kind::Function) || Self::is_static_func(f) => {
                        Ok(Ok((f, obj)))
                    }
                    _ => Ok(Err(self.get_attr(obj, name)?)),
                }
            }
            Some(Kind::Class | Kind::Module | Kind::Super | Kind::Function) => {
                Ok(Err(self.get_attr(obj, name)?))
            }
            _ if obj.as_static().is_some() => Ok(Err(self.get_attr(obj, name)?)),
            _ => match self.builtin_method(obj, name) {
                Some(m) => Ok(Ok((Value::static_obj(m), obj))),
                None => Ok(Err(self.get_attr(obj, name)?)),
            },
        }
    }

    /// `obj.name = value`. Returns a call to make if a property setter handles it.
    pub(crate) fn set_attr(&mut self, obj: Value, name: Value, value: Value) -> R<Option<Flow>> {
        match self.kind_of(obj) {
            Some(Kind::Instance) => {
                let class = self.class_of(obj);
                if let Some(a) = self.class_lookup(class, name)?
                    && self.is_property(a)
                {
                    let setter = self.field(a, 2);
                    if setter.is_none() {
                        let n = self.string(name).unwrap_or_default();
                        return Err(self.exc(
                            cls::ATTRIBUTE_ERROR,
                            format!("property '{n}' has no setter"),
                        ));
                    }
                    return Ok(Some(Flow::Call(setter, vec![obj, value], Action::Discard)));
                }
                match self.field_slot(class, name)? {
                    Some(i) => {
                        self.set_field(obj, i, value);
                        Ok(None)
                    }
                    None => {
                        let cname = self.class_name(class);
                        let n = self.string(name).unwrap_or_default();
                        Err(self.exc(
                            cls::ATTRIBUTE_ERROR,
                            format!(
                                "'{cname}' object has no attribute '{n}' (ComputePy classes have a fixed set of attributes: assign self.{n} in a method of {cname} or declare '{n}: ...' in the class body)"
                            ),
                        ))
                    }
                }
            }
            Some(Kind::Class) => {
                let dict = self.field(obj, CLS_DICT);
                self.table_set(dict, name, value)?;
                self.class_changed();
                Ok(None)
            }
            Some(Kind::Module) => {
                let dict = self.module_dict(obj);
                self.table_set(dict, name, value)?;
                Ok(None)
            }
            _ => {
                let t = self.type_name(obj);
                let n = self.string(name).unwrap_or_default();
                Err(self.exc(
                    cls::ATTRIBUTE_ERROR,
                    format!("'{t}' object attribute '{n}' is read-only"),
                ))
            }
        }
    }

    /// `del obj.name`
    pub(crate) fn del_attr(&mut self, obj: Value, name: Value) -> R<()> {
        match self.kind_of(obj) {
            Some(Kind::Instance) => {
                let class = self.class_of(obj);
                if class.as_static().is_none()
                    && let Some(i) = self.field_slot(class, name)?
                    && !self.field(obj, i).is_unbound()
                {
                    self.set_field(obj, i, Value::UNBOUND);
                    return Ok(());
                }
                Err(self.attribute_error(obj, name))
            }
            Some(Kind::Class | Kind::Module) => {
                let is_class = self.is_kind(obj, Kind::Class);
                let dict = if is_class {
                    self.field(obj, CLS_DICT)
                } else {
                    self.module_dict(obj)
                };
                match self.table_remove(dict, name)? {
                    Some(_) => {
                        if is_class {
                            self.class_changed();
                        }
                        Ok(())
                    }
                    None => Err(self.attribute_error(obj, name)),
                }
            }
            _ => Err(self.attribute_error(obj, name)),
        }
    }

    /// Invalidates inline caches that depend on class contents.
    pub(crate) fn class_changed(&mut self) {
        self.class_version = self.class_version.wrapping_add(1);
    }
}
