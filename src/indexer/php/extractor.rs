use tree_sitter::{Node, Tree};

#[derive(Debug, Clone)]
pub struct PhpParam {
    pub name: String,
    pub type_hint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PhpSymbol {
    pub symbol_type: SymbolType,
    pub fqn: String,
    pub local_name: String,
    /// For methods: owning class FQN. For nothing else: None.
    pub parent_fqn: Option<String>,
    pub line_start: u32,
    pub line_end: u32,
    pub is_api: bool,
    pub return_type: Option<String>,
    pub parameters: Vec<PhpParam>,
    pub docblock: Option<String>,
    /// Constructor injection deps (type hints from __construct params)
    pub constructor_deps: Vec<String>,
    pub implements: Vec<String>,
    pub extends: Option<String>,
    /// Event names dispatched: from ->_eventManager->dispatch('name') or $this->_eventManager->dispatch
    pub dispatched_events: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SymbolType {
    Class,
    Interface,
    Trait,
    Method,
}

impl SymbolType {
    pub fn as_str(&self) -> &'static str {
        match self {
            SymbolType::Class => "class",
            SymbolType::Interface => "interface",
            SymbolType::Trait => "trait",
            SymbolType::Method => "method",
        }
    }
}

pub struct Extractor<'a> {
    source: &'a [u8],
    namespace: String,
}

impl<'a> Extractor<'a> {
    pub fn new(source: &'a [u8]) -> Self {
        Self { source, namespace: String::new() }
    }

    pub fn extract(&mut self, tree: &'a Tree) -> Vec<PhpSymbol> {
        let root = tree.root_node();
        self.namespace = self.extract_namespace(root);
        let mut symbols = Vec::new();
        self.visit_top_level(root, &mut symbols);
        symbols
    }

    fn node_text(&self, node: Node) -> &str {
        node.utf8_text(self.source).unwrap_or("")
    }

    fn extract_namespace(&self, root: Node) -> String {
        let mut cursor = root.walk();
        for child in root.children(&mut cursor) {
            if child.kind() == "namespace_definition" {
                if let Some(name_node) = child.child_by_field_name("name") {
                    return self.node_text(name_node).to_string();
                }
            }
        }
        String::new()
    }

    fn qualify(&self, name: &str) -> String {
        if self.namespace.is_empty() {
            name.to_string()
        } else {
            format!("{}\\{}", self.namespace, name)
        }
    }

    fn visit_top_level(&self, root: Node, symbols: &mut Vec<PhpSymbol>) {
        let mut cursor = root.walk();
        for child in root.children(&mut cursor) {
            match child.kind() {
                "class_declaration" => {
                    if let Some(sym) = self.extract_class(child, SymbolType::Class) {
                        let class_fqn = sym.fqn.clone();
                        symbols.push(sym);
                        self.extract_methods(child, &class_fqn, symbols);
                    }
                }
                "interface_declaration" => {
                    if let Some(sym) = self.extract_class(child, SymbolType::Interface) {
                        let class_fqn = sym.fqn.clone();
                        symbols.push(sym);
                        self.extract_methods(child, &class_fqn, symbols);
                    }
                }
                "trait_declaration" => {
                    if let Some(sym) = self.extract_class(child, SymbolType::Trait) {
                        let class_fqn = sym.fqn.clone();
                        symbols.push(sym);
                        self.extract_methods(child, &class_fqn, symbols);
                    }
                }
                _ => {}
            }
        }
    }

    fn extract_class(&self, node: Node, kind: SymbolType) -> Option<PhpSymbol> {
        let name_node = node.child_by_field_name("name")?;
        let local_name = self.node_text(name_node).to_string();
        let fqn = self.qualify(&local_name);

        let docblock = self.preceding_docblock(node);
        let is_api = docblock.as_deref().map(|d| d.contains("@api")).unwrap_or(false);

        let mut implements = Vec::new();
        let mut extends = None;

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            match child.kind() {
                "base_clause" => {
                    // extends
                    let mut c = child.walk();
                    for n in child.children(&mut c) {
                        if n.kind() == "qualified_name" || n.kind() == "name" {
                            extends = Some(self.node_text(n).to_string());
                        }
                    }
                }
                "class_implements" => {
                    let mut c = child.walk();
                    for n in child.children(&mut c) {
                        if n.kind() == "qualified_name" || n.kind() == "name" {
                            implements.push(self.node_text(n).to_string());
                        }
                    }
                }
                _ => {}
            }
        }

        // Find dispatched events and constructor deps
        let dispatched_events = self.find_dispatched_events(node);
        let constructor_deps = self.find_constructor_deps(node);

        Some(PhpSymbol {
            symbol_type: kind,
            fqn,
            local_name,
            parent_fqn: None,
            line_start: node.start_position().row as u32,
            line_end: node.end_position().row as u32,
            is_api,
            return_type: None,
            parameters: Vec::new(),
            docblock,
            constructor_deps,
            implements,
            extends,
            dispatched_events,
        })
    }

    fn extract_methods(&self, class_node: Node, class_fqn: &str, symbols: &mut Vec<PhpSymbol>) {
        let body = match class_node.child_by_field_name("body") {
            Some(b) => b,
            None => return,
        };
        let mut cursor = body.walk();
        for child in body.children(&mut cursor) {
            if child.kind() == "method_declaration" {
                if let Some(sym) = self.extract_method(child, class_fqn) {
                    symbols.push(sym);
                }
            }
        }
    }

    fn extract_method(&self, node: Node, class_fqn: &str) -> Option<PhpSymbol> {
        let name_node = node.child_by_field_name("name")?;
        let local_name = self.node_text(name_node).to_string();
        let fqn = format!("{}::{}", class_fqn, local_name);

        let return_type = node
            .child_by_field_name("return_type")
            .map(|n| self.node_text(n).trim_start_matches(':').trim().to_string());

        let parameters = node
            .child_by_field_name("parameters")
            .map(|params_node| self.extract_params(params_node))
            .unwrap_or_default();

        let docblock = self.preceding_docblock(node);
        let is_api = docblock.as_deref().map(|d| d.contains("@api")).unwrap_or(false);

        Some(PhpSymbol {
            symbol_type: SymbolType::Method,
            fqn,
            local_name,
            parent_fqn: Some(class_fqn.to_string()),
            line_start: node.start_position().row as u32,
            line_end: node.end_position().row as u32,
            is_api,
            return_type,
            parameters,
            docblock,
            constructor_deps: Vec::new(),
            implements: Vec::new(),
            extends: None,
            dispatched_events: Vec::new(),
        })
    }

    fn extract_params(&self, params_node: Node) -> Vec<PhpParam> {
        let mut params = Vec::new();
        let mut cursor = params_node.walk();
        for child in params_node.children(&mut cursor) {
            if child.kind() == "simple_parameter" || child.kind() == "variadic_parameter" {
                let name = child
                    .child_by_field_name("name")
                    .map(|n| self.node_text(n).to_string())
                    .unwrap_or_default();
                let type_hint = child
                    .child_by_field_name("type")
                    .map(|n| self.node_text(n).to_string());
                params.push(PhpParam { name, type_hint });
            }
        }
        params
    }

    fn find_constructor_deps(&self, class_node: Node) -> Vec<String> {
        let body = match class_node.child_by_field_name("body") {
            Some(b) => b,
            None => return Vec::new(),
        };
        let mut cursor = body.walk();
        for child in body.children(&mut cursor) {
            if child.kind() == "method_declaration" {
                let name = child
                    .child_by_field_name("name")
                    .map(|n| self.node_text(n))
                    .unwrap_or("");
                if name == "__construct" {
                    if let Some(params) = child.child_by_field_name("parameters") {
                        return self
                            .extract_params(params)
                            .into_iter()
                            .filter_map(|p| p.type_hint)
                            .collect();
                    }
                }
            }
        }
        Vec::new()
    }

    fn find_dispatched_events(&self, class_node: Node) -> Vec<String> {
        let mut events = Vec::new();
        self.walk_for_dispatch(class_node, &mut events);
        events.dedup();
        events
    }

    fn walk_for_dispatch(&self, node: Node, events: &mut Vec<String>) {
        // Look for method_call_expression where method name is "dispatch"
        if node.kind() == "member_call_expression" {
            let name = node.child_by_field_name("name").map(|n| self.node_text(n)).unwrap_or("");
            if name == "dispatch" {
                // First argument should be the event name string
                if let Some(args) = node.child_by_field_name("arguments") {
                    let mut c = args.walk();
                    for arg in args.children(&mut c) {
                        if arg.kind() == "argument" {
                            let mut ac = arg.walk();
                            for val in arg.children(&mut ac) {
                                if val.kind() == "string" || val.kind() == "encapsed_string" {
                                    let raw = self.node_text(val);
                                    let clean = raw.trim_matches(|c| c == '\'' || c == '"');
                                    if !clean.is_empty() && !clean.contains('$') {
                                        events.push(clean.to_string());
                                    }
                                }
                            }
                            break; // only first arg
                        }
                    }
                }
            }
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk_for_dispatch(child, events);
        }
    }

    fn preceding_docblock(&self, node: Node) -> Option<String> {
        // tree-sitter PHP attaches comments as preceding siblings
        let mut sibling = node.prev_named_sibling();
        while let Some(sib) = sibling {
            match sib.kind() {
                "comment" => {
                    let text = self.node_text(sib);
                    if text.starts_with("/**") {
                        return Some(text.to_string());
                    }
                    sibling = sib.prev_named_sibling();
                }
                _ => break,
            }
        }
        None
    }
}
