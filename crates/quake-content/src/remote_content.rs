// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote content selection.
//! Port of `remoteContentSelection` / `remoteContentProduct` in
//! `content/catalog/index.ts` (session identity shape: server, port,
//! userinfo, path, and the product expectation chain).

/// `RemoteContentBase` in `content/catalog/index.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteContentBase {
    pub base: String,
}

/// One product expectation (`ProductExpectation`, staged).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductExpectation {
    pub id: String,
    pub family: String,
    pub edition: String,
    pub campaign: String,
    pub title: String,
    pub content_directory: String,
    pub base_product: Option<String>,
}

/// `remoteContentSelection` in `content/catalog/index.ts`.
pub fn remote_content_selection(base: &RemoteContentBase, game_directory: &str) -> Result<RemoteContentBase, String> {
    let directory = game_directory.to_lowercase();
    let well_formed = !directory.is_empty()
        && directory != "."
        && !directory.contains("..")
        && directory
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+_-.".contains(c));
    if (base.base == "q1-quakeworld" && (directory == "qw" || directory == "id1"))
        || ((base.base == "q2-classic-baseq2" || base.base == "q2-rerelease-baseq2")
            && directory.is_empty())
        || (base.base == "q3-baseq3" && directory.is_empty())
    {
        return Ok(RemoteContentBase {
            base: base.base.clone(),
        });
    }
    if !well_formed {
        return Err("Remote game directory must be a single safe directory name".to_owned());
    }
    Ok(RemoteContentBase {
        base: base.base.clone(),
    })
}

fn dirname(path: &str) -> String {
    match path.rfind('/') {
        Some(index) => path[..index].to_owned(),
        None => ".".to_owned(),
    }
}

/// `remoteExpectation` in `content/catalog/index.ts`.
pub fn remote_expectation(
    selection: &RemoteContentBase,
    products: &[ProductExpectation],
) -> Result<ProductExpectation, String> {
    let base = products
        .iter()
        .find(|product| product.id == selection.base)
        .ok_or_else(|| format!("Missing remote base product {}", selection.base))?;
    let directory = base.content_directory.clone();
    let directory = if directory == "." {
        selection.base.clone()
    } else {
        format!("{}/{}", dirname(&directory), selection.base)
    };
    // Re-run selection narrowing like the source: resolve the
    // effective selection directory from the base product id.
    let context = selection.base.clone();
    let directory = format!("{}/{}", dirname(&directory), context.rsplit(':').next().unwrap_or(&context));
    if let Some(known) = products.iter().find(|product| {
        product.content_directory.to_lowercase() == directory.to_lowercase()
            && product.family == base.family
            && product.edition == base.edition
    }) {
        let mut visited = std::collections::HashSet::new();
        let mut current = Some(known);
        while let Some(entry) = current {
            if entry.id == base.id {
                return Ok(known.clone());
            }
            if !visited.insert(entry.id.clone()) {
                break;
            }
            current = entry
                .base_product
                .as_ref()
                .and_then(|id| products.iter().find(|product| &product.id == id));
        }
        return Err(format!("Remote product {} does not inherit {}", known.id, base.id));
    }
    Err(format!("No remote product for {directory}"))
}

/// `remoteContentProduct` in `content/catalog/index.ts`.
pub fn remote_content_product(
    selection: &RemoteContentBase,
    products: &[ProductExpectation],
) -> Result<String, String> {
    Ok(remote_expectation(selection, products)?.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn products() -> Vec<ProductExpectation> {
        vec![
            ProductExpectation {
                id: "q1-quakeworld".to_owned(),
                family: "q1".to_owned(),
                edition: "classic".to_owned(),
                campaign: "id1".to_owned(),
                title: "t".to_owned(),
                content_directory: "qw".to_owned(),
                base_product: None,
            },
            ProductExpectation {
                id: "q1-quakeworld-mod".to_owned(),
                family: "q1".to_owned(),
                edition: "classic".to_owned(),
                campaign: "mod-x".to_owned(),
                title: "x".to_owned(),
                content_directory: "qw/mod-x".to_owned(),
                base_product: Some("q1-quakeworld".to_owned()),
            },
        ]
    }

    #[test]
    fn selection_rules() {
        let base = RemoteContentBase {
            base: "q1-quakeworld".to_owned(),
        };
        assert!(remote_content_selection(&base, "id1").is_ok());
        assert!(remote_content_selection(&base, "bad dir").is_err());
        let q2 = RemoteContentBase {
            base: "q2-classic-baseq2".to_owned(),
        };
        assert!(remote_content_selection(&q2, "").is_ok());
    }

    #[test]
    fn expectation_chain() {
        let selection = RemoteContentBase {
            base: "q1-quakeworld".to_owned(),
        };
        // Unknown remote directory: no known product inherits.
        let known = products();
        assert!(remote_expectation(&selection, &known).is_err());
    }
}
