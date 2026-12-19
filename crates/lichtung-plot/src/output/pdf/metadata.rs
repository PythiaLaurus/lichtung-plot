//! PDF 1.7 document information and the corresponding UTF-8 XMP packet.
use super::{
    data,
    writer::{Name, Ref, Str, TextStr},
    Document, Result,
};
use crate::output::DocumentMetadata;
use chrono::{DateTime, Utc};
use std::fmt::Write;

fn xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\r', "&#13;")
}

impl Document {
    pub(super) fn metadata(&mut self, meta: &DocumentMetadata) -> Result<Ref> {
        let info_id = self.id()?;
        let mut info = self.pdf.document_info(info_id);
        let mut packet = String::from(
            r#"<?xpacket begin="﻿" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:pdf="http://ns.adobe.com/pdf/1.3/">
"#,
        );
        if let Some(title) = &meta.title {
            info.title(TextStr(title));
            let _ = writeln!(
                packet,
                r#"<dc:title><rdf:Alt><rdf:li xml:lang="x-default">{}</rdf:li></rdf:Alt></dc:title>"#,
                xml(title)
            );
        }
        if let Some(author) = &meta.author {
            info.author(TextStr(author));
            let _ = writeln!(
                packet,
                "<dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>",
                xml(author)
            );
        }
        if let Some(subject) = &meta.subject {
            info.subject(TextStr(subject));
            let _ = writeln!(
                packet,
                r#"<dc:description><rdf:Alt><rdf:li xml:lang="x-default">{}</rdf:li></rdf:Alt></dc:description>"#,
                xml(subject)
            );
        }
        if let Some(creator) = &meta.creator {
            info.creator(TextStr(creator));
            let _ = writeln!(
                packet,
                "<xmp:CreatorTool>{}</xmp:CreatorTool>",
                xml(creator)
            );
        }
        if !meta.keywords.is_empty() {
            let joined = meta.keywords.join(", ");
            info.keywords(TextStr(&joined));
            let _ = writeln!(packet, "<pdf:Keywords>{}</pdf:Keywords>", xml(&joined));
            packet.push_str("<dc:subject><rdf:Bag>");
            for keyword in &meta.keywords {
                let _ = write!(packet, "<rdf:li>{}</rdf:li>", xml(keyword));
            }
            packet.push_str("</rdf:Bag></dc:subject>\n");
        }
        if let Some(time) = &meta.creation_time {
            let utc =
                DateTime::<Utc>::from_timestamp(time.seconds(), 0).expect("validated PDF date");
            let date = utc.format("D:%Y%m%d%H%M%SZ").to_string();
            info.pair(Name(b"CreationDate"), Str(date.as_bytes()));
            let _ = writeln!(
                packet,
                "<xmp:CreateDate>{}</xmp:CreateDate>",
                utc.format("%Y-%m-%dT%H:%M:%SZ")
            );
        }
        drop(info);
        packet.push_str("</rdf:Description>\n</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>");
        let id = self.id()?;
        self.pdf.metadata(id, data(packet.as_bytes())?);
        Ok(id)
    }
}
