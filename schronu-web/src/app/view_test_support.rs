use std::{any::Any, rc::Rc, sync::Once};

use dioxus::dioxus_core::{AttributeValue, ElementId, Mutation};
use dioxus::html::SerializedMouseData;
use dioxus::prelude::*;

pub fn rebuild_with_click_listeners(dom: &mut VirtualDom) -> Vec<ElementId> {
    rebuild_with_event_listeners(dom, "click")
}

pub fn rebuild_with_class_click_listeners(dom: &mut VirtualDom, class: &str) -> Vec<ElementId> {
    ensure_event_converter();
    class_click_listeners(dom.rebuild_to_vec().edits, class)
}

pub fn class_click_listeners(edits: Vec<Mutation>, class: &str) -> Vec<ElementId> {
    let matching: std::collections::HashSet<_> = edits
        .iter()
        .filter_map(|mutation| match mutation {
            Mutation::SetAttribute {
                name: "class",
                value: AttributeValue::Text(classes),
                id,
                ..
            } if classes.split_ascii_whitespace().any(|c| c == class) => Some(*id),
            _ => None,
        })
        .collect();
    click_listener_ids(edits)
        .into_iter()
        .filter(|id| matching.contains(id))
        .collect()
}

pub fn render_with_click_listeners(dom: &mut VirtualDom) -> Vec<ElementId> {
    ensure_event_converter();
    click_listener_ids(dom.render_immediate_to_vec().edits)
}

fn click_listener_ids(mutations: Vec<Mutation>) -> Vec<ElementId> {
    event_listener_ids(mutations, "click")
}

pub fn rebuild_with_event_listeners(
    dom: &mut VirtualDom,
    event_name: &'static str,
) -> Vec<ElementId> {
    ensure_event_converter();
    event_listener_ids(dom.rebuild_to_vec().edits, event_name)
}

pub fn rebuild_with_named_event_listeners(dom: &mut VirtualDom) -> Vec<(String, ElementId)> {
    ensure_event_converter();
    dom.rebuild_to_vec()
        .edits
        .into_iter()
        .filter_map(|mutation| match mutation {
            Mutation::NewEventListener { name, id } => Some((name.to_owned(), id)),
            _ => None,
        })
        .collect()
}

pub fn event_listener_ids(mutations: Vec<Mutation>, event_name: &str) -> Vec<ElementId> {
    mutations
        .into_iter()
        .filter_map(|mutation| match mutation {
            Mutation::NewEventListener { name, id } if name == event_name => Some(id),
            _ => None,
        })
        .collect()
}

pub fn dispatch_click(dom: &VirtualDom, element_id: ElementId) {
    dispatch_platform_event(
        dom,
        "click",
        element_id,
        Box::<SerializedMouseData>::default(),
    );
}

pub fn dispatch_platform_event(
    dom: &VirtualDom,
    event_name: &'static str,
    element_id: ElementId,
    data: Box<dyn Any>,
) {
    ensure_event_converter();
    let event = Event::new(Rc::new(PlatformEventData::new(data)) as Rc<dyn Any>, true);
    dom.runtime().handle_event(event_name, event, element_id);
}

fn ensure_event_converter() {
    static EVENT_CONVERTER: Once = Once::new();
    EVENT_CONVERTER.call_once(|| {
        set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));
    });
}

pub fn rebuild_with_click_listener_for_label(dom: &mut VirtualDom, label: &str) -> ElementId {
    ensure_event_converter();
    let edits = dom.rebuild_to_vec().edits;
    let id = edits
        .iter()
        .find_map(|edit| match edit {
            Mutation::SetAttribute {
                name: "aria-label",
                value: AttributeValue::Text(value),
                id,
                ..
            } if value == label => Some(*id),
            _ => None,
        })
        .expect("labelled control must exist");
    assert!(edits.iter().any(|edit| matches!(edit, Mutation::NewEventListener { name, id: listener } if name == "click" && *listener == id)));
    id
}

#[cfg(feature = "server")]
pub fn event_listener_for_control(
    dom: &VirtualDom,
    event: &str,
    control: Control<'_>,
) -> ElementId {
    use dioxus::dioxus_core::{DynamicNode, TemplateAttribute, TemplateNode, VNode};

    fn find(
        dom: &VirtualDom,
        vnode: &VNode,
        nodes: &[TemplateNode],
        event: &str,
        control: Control<'_>,
    ) -> Option<ElementId> {
        nodes.iter().find_map(|node| match node {
            TemplateNode::Element { tag, attrs, children, .. } => {
                let matches = match control {
                    Control::Attribute(name, expected) => attrs.iter().any(|attr| match attr {
                        TemplateAttribute::Static { name: key, value, .. } => {
                            *key == name && *value == expected
                        }
                        TemplateAttribute::Dynamic { id } => vnode.dynamic_attrs[*id].iter().any(
                            |attr| {
                                attr.name == name
                                    && matches!(&attr.value, AttributeValue::Text(value) if value == expected)
                            },
                        ),
                    }),
                    Control::ButtonText(expected) => {
                        *tag == "button" && children.iter().any(
                            |child| matches!(child, TemplateNode::Text { text } if *text == expected),
                        )
                    }
                };
                if matches {
                    for attr in *attrs {
                        if let TemplateAttribute::Dynamic { id } = attr {
                            if vnode.dynamic_attrs[*id].iter().any(|attr| {
                                attr.name == event && matches!(attr.value, AttributeValue::Listener(_))
                            }) {
                                return vnode.mounted_dynamic_attribute(*id, dom);
                            }
                        }
                    }
                }
                find(dom, vnode, children, event, control)
            }
            TemplateNode::Dynamic { id } => match &vnode.dynamic_nodes[*id] {
                DynamicNode::Component(component) => {
                    let child = component.mounted_scope(*id, vnode, dom)?.try_root_node()?;
                    find(dom, child, child.template.roots, event, control)
                }
                DynamicNode::Fragment(children) => children.iter().find_map(|child| {
                    find(dom, child, child.template.roots, event, control)
                }),
                _ => None,
            },
            TemplateNode::Text { .. } => None,
        })
    }

    let root = dom.base_scope().root_node();
    find(
        dom,
        root,
        root.template.roots,
        &format!("on{event}"),
        control,
    )
    .unwrap_or_else(|| panic!("missing {event} listener for {control:?}"))
}

#[cfg(feature = "server")]
#[derive(Clone, Copy, Debug)]
pub enum Control<'a> {
    Attribute(&'a str, &'a str),
    ButtonText(&'a str),
}
