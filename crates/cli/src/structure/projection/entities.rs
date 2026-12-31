use std::collections::{BTreeMap, BTreeSet};

use gosanja_core::identity::{Parsed, escape_component, parse};
use gosanja_core::validate::ReadSnapshot;
use gosanja_schema::position::{Range, Site};
use gosanja_schema::snapshot::{EntityRow, Manifest, split_scoped_key};

use super::Graph;
use super::edges::selected_sites;
use crate::structure::policy::{GroupBy, Policy, Rule, TargetPlacement};

pub(in crate::structure) fn definition_paths(entity: &EntityRow) -> impl Iterator<Item = &str> {
    definition_sites(entity).map(|(path, _)| path)
}

pub(super) fn definition_sites(entity: &EntityRow) -> impl Iterator<Item = (&str, Range)> {
    entity
        .def
        .iter()
        .map(|def| (def.file.as_str(), def.name))
        .chain(
            entity
                .decls
                .iter()
                .flatten()
                .map(|decl| (decl.file.as_str(), decl.name)),
        )
}

pub(super) fn package_key(manager: &str, name: &str) -> String {
    format!("{}:{}", escape_component(manager), escape_component(name))
}

fn package_id(
    entity: &EntityRow,
    packages: &BTreeMap<String, usize>,
    composite: bool,
) -> Option<usize> {
    if let Some(raw) = entity.symbol.as_deref() {
        let Ok(Parsed::Global(symbol)) = parse(raw) else {
            return None;
        };
        let prefix = package_key(&symbol.manager, &symbol.package);
        return packages.get(&prefix).copied();
    }
    let key = if composite {
        split_scoped_key(&entity.key)?.1
    } else {
        &entity.key
    };
    let (manager, rest) = key.split_once(':')?;
    let (package, _) = rest.split_once(':')?;
    packages.get(&format!("{manager}:{package}")).copied()
}

fn test_entities<'a>(
    snapshot: &'a ReadSnapshot,
    rule: &Rule,
    entities: &BTreeMap<&'a str, &'a EntityRow>,
) -> BTreeSet<&'a str> {
    let attributes: BTreeSet<_> = snapshot
        .syntax
        .iter()
        .filter(|(_, row)| {
            rule.test_attribute_pattern.as_ref().is_some_and(|pattern| {
                row.attributes.iter().flatten().any(|attribute| {
                    let normalized: String =
                        attribute.chars().filter(|c| !c.is_whitespace()).collect();
                    pattern.is_match(&normalized)
                })
            })
        })
        .map(|(_, row)| row.key.as_str())
        .collect();
    let direct_test = |entity: &EntityRow| {
        let mut paths = definition_paths(entity).peekable();
        attributes.contains(entity.key.as_str())
            || rule.test_entity_and_ancestors
                && paths.peek().is_some()
                && paths.all(|path| rule.test_site(path))
    };
    entities
        .iter()
        .filter_map(|(&key, &entity)| {
            std::iter::successors(Some(entity), |row| {
                rule.test_entity_and_ancestors
                    .then(|| {
                        row.parent
                            .as_deref()
                            .and_then(|parent| entities.get(parent).copied())
                    })
                    .flatten()
            })
            .any(direct_test)
            .then_some(key)
        })
        .collect()
}

pub(super) struct EntityIndex<'a> {
    pub(super) entities: BTreeMap<&'a str, &'a EntityRow>,
    pub(super) tests: BTreeSet<&'a str>,
    pub(super) packages: BTreeMap<String, usize>,
    pub(super) packages_by_entity: BTreeMap<&'a str, usize>,
    members: BTreeMap<&'a str, Vec<&'a EntityRow>>,
    virtual_paths: BTreeMap<&'a str, BTreeSet<&'a str>>,
}

pub(super) fn index_entities<'a>(
    graph: &Graph<'_>,
    snapshot: &'a ReadSnapshot,
    policy: &Policy,
    rule: &Rule,
) -> EntityIndex<'a> {
    let entities: BTreeMap<_, _> = snapshot
        .entities
        .iter()
        .map(|(_, entity)| (entity.key.as_str(), entity))
        .collect();
    let tests = test_entities(snapshot, rule, &entities);
    let packages: BTreeMap<_, _> = policy
        .modules
        .iter()
        .filter_map(|module| {
            let package = module.package.as_ref()?;
            let id = graph.nodes.binary_search(&module.name.as_str()).ok()?;
            Some((package_key(&package.manager, &package.name), id))
        })
        .collect();
    let packages_by_entity: BTreeMap<_, _> = if rule.group_by == GroupBy::WorkspacePackage {
        let composite = snapshot
            .manifest
            .as_ref()
            .is_some_and(Manifest::is_composite);
        entities
            .iter()
            .filter_map(|(&key, entity)| {
                package_id(entity, &packages, composite).map(|id| (key, id))
            })
            .collect()
    } else {
        BTreeMap::new()
    };
    let mut members: BTreeMap<&str, Vec<&EntityRow>> = BTreeMap::new();
    for &entity in entities.values() {
        if let Some(group) = entity.member_of.as_deref() {
            members.entry(group).or_default().push(entity);
        }
    }
    let mut virtual_paths: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    if rule.group_by != GroupBy::WorkspacePackage
        && rule.target_placement != TargetPlacement::DirectDefinition
    {
        for &entity in entities.values() {
            for path in definition_paths(entity) {
                let mut parent = entity.parent.as_deref();
                while let Some((key, container)) =
                    parent.and_then(|key| entities.get_key_value(key))
                {
                    if !container.r#virtual || !virtual_paths.entry(*key).or_default().insert(path)
                    {
                        break;
                    }
                    parent = container.parent.as_deref();
                }
            }
        }
    }
    EntityIndex {
        entities,
        tests,
        packages,
        packages_by_entity,
        members,
        virtual_paths,
    }
}

pub(super) fn workspace_membership<'a>(
    graph: &Graph<'a>,
    snapshot: &'a ReadSnapshot,
    rule: &Rule,
    index: &EntityIndex<'a>,
) -> Vec<BTreeSet<&'a str>> {
    let mut groups = vec![BTreeSet::new(); graph.nodes.len()];
    for (&key, &group) in &index.packages_by_entity {
        groups[group].extend(
            definition_paths(index.entities[key]).filter(|path| graph.files.contains_key(path)),
        );
    }
    for (_, relation) in &snapshot.relations {
        if !rule.relations.contains(&relation.rel)
            || rule.exclude_tests
                && (index.tests.contains(relation.from.as_str())
                    || index.tests.contains(relation.to.as_str()))
        {
            continue;
        }
        if let Some(&group) = index.packages_by_entity.get(relation.from.as_str()) {
            groups[group].extend(
                selected_sites(rule, relation)
                    .map(Site::file)
                    .filter(|path| {
                        graph.files.contains_key(path)
                            && !(rule.exclude_tests && rule.test_site(path))
                    }),
            );
        }
    }
    groups
}

pub(super) fn target_groups(
    graph: &Graph<'_>,
    policy: &Policy,
    rule: &Rule,
    target: &EntityRow,
    index: &EntityIndex<'_>,
) -> Option<Vec<usize>> {
    let paths: Vec<_> = definition_paths(target)
        .chain(
            index
                .members
                .get(target.key.as_str())
                .into_iter()
                .flatten()
                .flat_map(|entity| definition_paths(entity)),
        )
        .chain(
            index
                .virtual_paths
                .get(target.key.as_str())
                .into_iter()
                .flatten()
                .copied(),
        )
        .collect();
    if !paths.is_empty() && paths.iter().all(|path| !policy.scope.contains(path)) {
        return None;
    }
    if rule.group_by == GroupBy::WorkspacePackage {
        return index
            .packages_by_entity
            .get(target.key.as_str())
            .map(|&id| vec![id]);
    }
    let groups: BTreeSet<_> = paths
        .iter()
        .filter_map(|path| graph.files.get(path))
        .flatten()
        .copied()
        .collect();
    if groups.is_empty() && !paths.is_empty() {
        return None;
    }
    Some(groups.into_iter().collect())
}
