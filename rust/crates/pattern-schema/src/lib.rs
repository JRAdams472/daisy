use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PatternDefinition {
    pub schema_version: u32,
    pub meta: PatternMeta,
    pub parameters: BTreeMap<String, Parameter>,
    pub layers: Vec<Layer>,
    pub points: BTreeMap<String, Point>,
    pub segments: BTreeMap<String, Segment>,
    pub curves: BTreeMap<String, Curve>,
    pub pieces: Vec<Piece>,
    pub ops: Vec<OpInvocation>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PatternMeta {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_user_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Parameter {
    pub kind: ParameterKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expr: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ParameterKind {
    Body,
    Construction,
    Derived,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Layer {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Point {
    pub layer: String,
    pub x: String,
    pub y: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Segment {
    pub layer: String,
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Curve {
    pub layer: String,
    pub tension: f64,
    pub through: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Piece {
    pub id: String,
    pub name: String,
    pub cut_quantity: u32,
    pub mirror_pair: bool,
    pub boundary: Vec<BoundaryEdge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grainline: Option<Grainline>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notches: Vec<Notch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dart_intakes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dart_folds: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drill_holes: Vec<DrillHole>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub internal_paths: Vec<InternalPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fold_edge: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<PieceLabel>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InternalPath {
    pub edge: EdgeRef,
    pub style: InternalPathStyle,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum InternalPathStyle {
    Placement,
    Buttonhole,
    Topstitching,
    FoldGuide,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PieceLabel {
    pub template: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_mm: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BoundaryEdge {
    pub edge: EdgeRef,
    pub allowance_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(untagged)]
#[ts(export)]
pub enum EdgeRef {
    Segment {
        segment: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reverse: Option<bool>,
    },
    Curve {
        curve: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reverse: Option<bool>,
    },
    InlinePoints {
        points: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tension: Option<f64>,
        // Present only so validation can reject it with a controlled error;
        // reverse is meaningless on inline spans (schema doc §9.5).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reverse: Option<bool>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Grainline {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Notch {
    pub point: String,
    pub style: NotchStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_deg: Option<f64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum NotchStyle {
    Single,
    Double,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DrillHole {
    pub center: String,
    pub radius_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OpInvocation {
    pub kind: String,
    #[serde(default)]
    pub params: serde_json::Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_documented_shape() {
        let json = r##"
        {
          "schemaVersion": 1,
          "meta": {
            "name": "Basic skirt",
            "source": "internal",
            "tags": ["skirt", "block"]
          },
          "parameters": {
            "waist": { "kind": "body", "defaultMm": 680, "minMm": 400, "maxMm": 1600 },
            "S": { "kind": "derived", "expr": "((hip + hipEase) - (waist + waistEase)) / 2" }
          },
          "layers": [{ "id": "back", "visible": true }],
          "points": {
            "cb waist": { "layer": "back", "x": "0", "y": "0", "roles": ["centre-back"] }
          },
          "segments": {
            "cb seam": { "layer": "back", "from": "cb waist", "to": "cb hem", "roles": ["centre-back"] }
          },
          "curves": {
            "back waist": { "layer": "back", "tension": 0.8, "through": ["cb waist", "back side waist"], "roles": ["waistline"] }
          },
          "pieces": [
            {
              "id": "back",
              "name": "Back",
              "cutQuantity": 2,
              "mirrorPair": true,
              "boundary": [
                { "edge": { "segment": "cb seam" }, "allowanceMm": 15 },
                { "edge": { "curve": "back waist" }, "allowanceMm": 10 },
                { "edge": { "points": ["cb hem", "back side hem"], "tension": 0.8 }, "allowanceMm": 40 }
              ],
              "grainline": { "from": "back grainline top", "to": "back grainline bottom" },
              "notches": [{ "point": "back hip notch", "style": "single" }],
              "dartIntakes": ["bd1 left leg"],
              "dartFolds": ["bd1 fold"],
              "drillHoles": [{ "center": "bd1 drill", "radiusMm": 3 }]
            }
          ],
          "ops": [{ "kind": "sleeve", "params": { "sizeIndex": 12 } }]
        }
        "##;

        let definition: PatternDefinition = serde_json::from_str(json).unwrap();

        assert_eq!(definition.schema_version, 1);
        assert_eq!(definition.meta.name, "Basic skirt");
        assert_eq!(definition.parameters["waist"].kind, ParameterKind::Body);
        assert_eq!(definition.parameters["S"].kind, ParameterKind::Derived);
        assert_eq!(definition.pieces[0].boundary.len(), 3);
        assert!(matches!(
            definition.pieces[0].boundary[0].edge,
            EdgeRef::Segment { .. }
        ));
        assert!(matches!(
            definition.pieces[0].boundary[1].edge,
            EdgeRef::Curve { .. }
        ));
        assert!(matches!(
            definition.pieces[0].boundary[2].edge,
            EdgeRef::InlinePoints { .. }
        ));
        assert_eq!(definition.ops[0].params["sizeIndex"], 12);
    }

    #[test]
    fn serializes_with_schema_field_names() {
        let definition = PatternDefinition {
            schema_version: 1,
            meta: PatternMeta {
                name: "Basic skirt".to_string(),
                description: None,
                source: Some("internal".to_string()),
                tags: vec!["skirt".to_string()],
                author_user_id: None,
                parent_id: None,
            },
            parameters: BTreeMap::new(),
            layers: vec![],
            points: BTreeMap::new(),
            segments: BTreeMap::new(),
            curves: BTreeMap::new(),
            pieces: vec![],
            ops: vec![],
        };

        let value = serde_json::to_value(definition).unwrap();

        assert!(value.get("schemaVersion").is_some());
        assert!(value.get("schema_version").is_none());
        assert!(value["meta"].get("authorUserId").is_none());
    }
}
